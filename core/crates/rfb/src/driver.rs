use std::collections::VecDeque;

use crate::client::{
    self, DisplaySelection, PUSH_PAUSED, SET_PIXEL_FORMAT_BGRX, auto_framebuffer_update,
    auto_pasteboard, framebuffer_update_request,
};
use crate::decoder::ServerEvent;
use crate::encoding::{Encodings, Quality};
use crate::framebuffer::Rect;
use crate::metadata::Layout;
use crate::pacer::Pacing;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisplayChoice {
    #[default]
    Unchanged,
    // Asked for once a layout names the main display, and again whenever a layout shows another.
    Main,
    All,
    Display(u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamConfig {
    pub quality: Quality,
    pub display: DisplayChoice,
}

pub struct Outgoing {
    pub bytes: Vec<u8>,
    pub label: &'static str,
}

impl std::fmt::Debug for Outgoing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Outgoing")
            .field("label", &self.label)
            .field("len", &self.bytes.len())
            .finish()
    }
}

// The Standard session after the prelude, as measured against macOS 27: the pixel format and the
// encodings, then, once the Mac's layout has arrived and its update has ended,
// AutoFrameBufferUpdate over the whole framebuffer and one full request; the same again after
// every layout, since a layout drops the arming. While a display selection waits for the layout
// that names it, nothing is armed: a full request over the old framebuffer would have the Mac send
// the picture that is about to be replaced. It reads no clock: the caller decides when to pace,
// pause or give up waiting for a layout, and sends what poll_message hands out, in order.
pub struct StreamDriver {
    config: StreamConfig,
    outgoing: VecDeque<Outgoing>,
    framebuffer: Option<(u16, u16)>,
    layout: Option<Layout>,
    in_update: bool,
    rearm_due: bool,
    pasteboard_due: bool,
    selection_pending: bool,
    held_back: bool,
    armed_once: bool,
    // What the Mac pushes now; a layout drops it.
    armed: Option<Rect>,
    main_requested: Option<u32>,
    paused: bool,
    pacing: Pacing,
}

impl StreamDriver {
    pub fn new(config: StreamConfig) -> Self {
        let mut driver = Self {
            config,
            outgoing: VecDeque::new(),
            framebuffer: None,
            layout: None,
            in_update: false,
            rearm_due: false,
            pasteboard_due: false,
            selection_pending: false,
            held_back: false,
            armed_once: false,
            armed: None,
            main_requested: None,
            paused: false,
            pacing: Pacing::Immediate,
        };
        driver.send(SET_PIXEL_FORMAT_BGRX.to_vec(), "SetPixelFormat");
        driver.send(
            Encodings::standard(config.quality).message(),
            "SetEncodings",
        );
        driver.select(config.display);
        driver
    }

    pub fn poll_message(&mut self) -> Option<Outgoing> {
        self.outgoing.pop_front()
    }

    pub fn handle(&mut self, event: &ServerEvent) {
        match event {
            ServerEvent::UpdateBegin => self.in_update = true,
            ServerEvent::Layout(layout) => {
                self.framebuffer = Some(layout.framebuffer);
                if self.selection_pending && self.confirms(layout) {
                    self.selection_pending = false;
                }
                // zDesk's order: the pasteboard watch goes again after each layout of a session
                // on a virtual display or off the console, ahead of the arming.
                self.pasteboard_due = layout.flags.virtual_or_off_console();
                self.layout = Some(layout.clone());
                self.armed = None;
                self.rearm_due = true;
            }
            ServerEvent::Resized { width, height } => {
                self.framebuffer = Some((*width, *height));
                self.armed = None;
                self.rearm_due = true;
            }
            ServerEvent::UpdateEnd => {
                self.in_update = false;
                if self.rearm_due {
                    self.rearm_due = false;
                    if std::mem::take(&mut self.pasteboard_due) {
                        self.send(auto_pasteboard(true).to_vec(), "AutoPasteboard(start)");
                    }
                    self.request_main_display();
                    self.held_back = true;
                    self.release();
                }
            }
            _ => {}
        }
    }

    // The caller's fallback after its own timeout, for a Mac that sent no layout or none that
    // names the selected display: arms over the last layout's framebuffer, or over the size
    // ServerInit gave when no layout came.
    pub fn arm_without_layout(&mut self, width: u16, height: u16) {
        if !self.awaiting_layout() {
            return;
        }
        if self.framebuffer.is_none() {
            self.framebuffer = Some((width, height));
        }
        self.selection_pending = false;
        self.held_back = true;
        if self.in_update {
            self.rearm_due = true;
        } else {
            self.release();
        }
    }

    // No layout yet, or a display selection that no layout has confirmed: nothing is armed.
    pub fn awaiting_layout(&self) -> bool {
        self.framebuffer.is_none() || self.selection_pending
    }

    // While the picture cannot be seen: the Mac stops pushing until resume, which asks for the
    // whole framebuffer at once rather than wait seconds for the Mac to send what changed.
    pub fn pause(&mut self) {
        if !self.paused {
            self.paused = true;
            self.arm(false);
        }
    }

    pub fn resume(&mut self) {
        if self.paused {
            self.paused = false;
            self.arm(true);
        }
    }

    // The level a Pacer returns; the interval changes, never the rectangle. The end of a drain
    // asks for the whole framebuffer, since the Mac pushed nothing meanwhile.
    pub fn set_pacing(&mut self, pacing: Pacing) {
        if pacing != self.pacing {
            let drained = self.pacing == Pacing::Draining;
            self.pacing = pacing;
            if !self.paused {
                self.arm(drained);
            }
        }
    }

    // One request for the whole framebuffer, as after a resume, for a picture that went wrong.
    // Nothing while the Mac is not armed, is paused or is being drained.
    pub fn refresh(&mut self) {
        let Some((width, height)) = self.framebuffer else {
            return;
        };
        if !self.armed_once
            || self.selection_pending
            || self.held_back
            || self.paused
            || self.pacing == Pacing::Draining
        {
            return;
        }
        let rect = Rect::new(0, 0, width, height);
        self.send(
            framebuffer_update_request(false, rect).to_vec(),
            "FramebufferUpdateRequest",
        );
    }

    // The Mac codes every rectangle in the first codec of the new list from its next update on.
    pub fn set_quality(&mut self, quality: Quality) {
        if quality != self.config.quality {
            self.config.quality = quality;
            self.send(Encodings::standard(quality).message(), "SetEncodings");
        }
    }

    pub fn select_display(&mut self, choice: DisplayChoice) {
        self.config.display = choice;
        self.main_requested = None;
        self.selection_pending = false;
        self.select(choice);
        if choice == DisplayChoice::Main {
            self.request_main_display();
        }
        if self.in_update {
            self.rearm_due |= self.held_back;
        } else {
            self.release();
        }
    }

    pub fn layout(&self) -> Option<&Layout> {
        self.layout.as_ref()
    }

    pub fn quality(&self) -> Quality {
        self.config.quality
    }

    pub fn pacing(&self) -> Pacing {
        self.pacing
    }

    fn select(&mut self, choice: DisplayChoice) {
        let (selection, label) = match choice {
            DisplayChoice::All => (DisplaySelection::All, "SetDisplay(all)"),
            DisplayChoice::Display(id) => (DisplaySelection::Display(id), "SetDisplay"),
            DisplayChoice::Unchanged | DisplayChoice::Main => return,
        };
        self.send(client::set_display(selection).to_vec(), label);
        self.selection_pending = true;
    }

    fn confirms(&self, layout: &Layout) -> bool {
        let single = layout.current.is_none() && layout.displays.len() == 1;
        match self.config.display {
            DisplayChoice::Unchanged => true,
            DisplayChoice::All => layout.current.is_none() || layout.displays.len() == 1,
            DisplayChoice::Display(id) => {
                layout.current == Some(id) || (single && layout.displays[0].id == id)
            }
            DisplayChoice::Main => layout
                .main_display()
                .is_some_and(|main| layout.current == Some(main.id) || single),
        }
    }

    // Asks once for each main display the Mac does not show, so that a Mac that will not show it
    // is not asked after every layout.
    fn request_main_display(&mut self) {
        if self.config.display != DisplayChoice::Main {
            return;
        }
        let Some(layout) = &self.layout else {
            return;
        };
        let Some(main) = layout.main_display() else {
            return;
        };
        let id = main.id;
        if self.confirms(layout) {
            self.main_requested = None;
        } else if self.main_requested != Some(id) {
            self.main_requested = Some(id);
            let message = client::set_display(DisplaySelection::Display(id));
            self.send(message.to_vec(), "SetDisplay(main)");
            self.selection_pending = true;
        }
    }

    fn release(&mut self) {
        if self.held_back && !self.selection_pending {
            self.held_back = false;
            self.arm(true);
        }
    }

    fn arm(&mut self, request: bool) {
        let Some((width, height)) = self.framebuffer else {
            return;
        };
        let rect = Rect::new(0, 0, width, height);
        let interval = if self.paused {
            PUSH_PAUSED
        } else {
            self.pacing.interval_us()
        };
        if self.selection_pending || self.held_back {
            // Until the layout of a new selection arrives the Mac goes on pushing over its old
            // arming, so a pause, a drain or a new pace still changes it, and a resume restores
            // it; none of that asks for a picture.
            if let Some(armed) = self.armed {
                self.send(
                    auto_framebuffer_update(interval, armed).to_vec(),
                    "AutoFrameBufferUpdate",
                );
            }
            return;
        }
        // The measured order: the pixel format goes again right before the first arming.
        if !self.armed_once {
            self.armed_once = true;
            self.send(SET_PIXEL_FORMAT_BGRX.to_vec(), "SetPixelFormat");
        }
        self.armed = Some(rect);
        self.send(
            auto_framebuffer_update(interval, rect).to_vec(),
            "AutoFrameBufferUpdate",
        );
        if request && !self.paused && self.pacing != Pacing::Draining {
            self.send(
                framebuffer_update_request(false, rect).to_vec(),
                "FramebufferUpdateRequest",
            );
        }
    }

    fn send(&mut self, bytes: Vec<u8>, label: &'static str) {
        self.outgoing.push_back(Outgoing { bytes, label });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::tests::{layout_payload, two_displays};

    fn drain(driver: &mut StreamDriver) -> Vec<(&'static str, Vec<u8>)> {
        std::iter::from_fn(|| driver.poll_message())
            .map(|o| (o.label, o.bytes))
            .collect()
    }

    fn labels(driver: &mut StreamDriver) -> Vec<&'static str> {
        drain(driver).into_iter().map(|(label, _)| label).collect()
    }

    fn layout(framebuffer: (u16, u16), current: Option<u32>) -> ServerEvent {
        let payload = layout_payload(framebuffer, current, &two_displays());
        ServerEvent::Layout(Layout::parse(&payload[2..]).unwrap())
    }

    #[test]
    fn arms_after_the_update_that_carried_the_layout() {
        let mut driver = StreamDriver::new(StreamConfig::default());
        let opening = drain(&mut driver);
        assert_eq!(
            opening[0],
            ("SetPixelFormat", SET_PIXEL_FORMAT_BGRX.to_vec())
        );
        assert_eq!(
            opening[1],
            ("SetEncodings", Encodings::standard(Quality::Full).message())
        );
        assert_eq!(opening.len(), 2);
        assert!(driver.awaiting_layout());
        driver.handle(&ServerEvent::UpdateBegin);
        driver.handle(&layout((2940, 1846), Some(1)));
        assert!(
            drain(&mut driver).is_empty(),
            "nothing before the update ends"
        );
        driver.handle(&ServerEvent::UpdateEnd);
        let armed = drain(&mut driver);
        let fb = Rect::new(0, 0, 2940, 1846);
        assert_eq!(
            armed,
            [
                ("SetPixelFormat", SET_PIXEL_FORMAT_BGRX.to_vec()),
                (
                    "AutoFrameBufferUpdate",
                    auto_framebuffer_update(0, fb).to_vec()
                ),
                (
                    "FramebufferUpdateRequest",
                    framebuffer_update_request(false, fb).to_vec()
                ),
            ]
        );
        driver.handle(&ServerEvent::UpdateEnd);
        assert!(drain(&mut driver).is_empty());
        driver.handle(&layout((4860, 1846), None));
        driver.handle(&ServerEvent::UpdateEnd);
        let fb = Rect::new(0, 0, 4860, 1846);
        assert_eq!(
            drain(&mut driver),
            [
                (
                    "AutoFrameBufferUpdate",
                    auto_framebuffer_update(0, fb).to_vec()
                ),
                (
                    "FramebufferUpdateRequest",
                    framebuffer_update_request(false, fb).to_vec()
                ),
            ]
        );
    }

    #[test]
    fn pauses_paces_and_resumes_over_the_same_rectangle() {
        let mut driver = StreamDriver::new(StreamConfig::default());
        drain(&mut driver);
        driver.pause();
        assert!(drain(&mut driver).is_empty(), "nothing armed yet");
        driver.handle(&layout((2940, 1846), Some(1)));
        driver.handle(&ServerEvent::UpdateEnd);
        let fb = Rect::new(0, 0, 2940, 1846);
        assert_eq!(
            drain(&mut driver)[1..],
            [(
                "AutoFrameBufferUpdate",
                auto_framebuffer_update(PUSH_PAUSED, fb).to_vec()
            )]
        );
        driver.resume();
        assert_eq!(
            drain(&mut driver),
            [
                (
                    "AutoFrameBufferUpdate",
                    auto_framebuffer_update(0, fb).to_vec()
                ),
                (
                    "FramebufferUpdateRequest",
                    framebuffer_update_request(false, fb).to_vec()
                ),
            ]
        );
        driver.set_pacing(Pacing::Behind);
        assert_eq!(
            drain(&mut driver),
            [(
                "AutoFrameBufferUpdate",
                auto_framebuffer_update(16_667, fb).to_vec()
            )]
        );
        driver.set_pacing(Pacing::Behind);
        assert!(drain(&mut driver).is_empty());
        driver.pause();
        driver.set_pacing(Pacing::FarBehind);
        assert_eq!(labels(&mut driver), ["AutoFrameBufferUpdate"]);
        driver.resume();
        assert_eq!(
            drain(&mut driver)[0],
            (
                "AutoFrameBufferUpdate",
                auto_framebuffer_update(33_333, fb).to_vec()
            )
        );
        driver.set_pacing(Pacing::Immediate);
        assert_eq!(
            drain(&mut driver),
            [(
                "AutoFrameBufferUpdate",
                auto_framebuffer_update(0, fb).to_vec()
            )]
        );
    }

    #[test]
    fn asks_for_the_main_display_once_a_layout_names_it() {
        let mut driver = StreamDriver::new(StreamConfig {
            quality: Quality::Adaptive,
            display: DisplayChoice::Main,
        });
        let opening = drain(&mut driver);
        assert_eq!(
            opening[1].1,
            Encodings::standard(Quality::Adaptive).message()
        );
        assert_eq!(opening.len(), 2);
        driver.handle(&layout((4860, 1846), None));
        driver.handle(&ServerEvent::UpdateEnd);
        assert_eq!(
            drain(&mut driver),
            [(
                "SetDisplay(main)",
                client::set_display(DisplaySelection::Display(1)).to_vec()
            )],
            "the combined framebuffer is not armed while the main display is asked for"
        );
        assert!(driver.awaiting_layout());
        driver.handle(&layout((2940, 1846), Some(1)));
        assert!(!driver.awaiting_layout());
        driver.handle(&ServerEvent::UpdateEnd);
        let fb = Rect::new(0, 0, 2940, 1846);
        assert_eq!(
            drain(&mut driver),
            [
                ("SetPixelFormat", SET_PIXEL_FORMAT_BGRX.to_vec()),
                (
                    "AutoFrameBufferUpdate",
                    auto_framebuffer_update(0, fb).to_vec()
                ),
                (
                    "FramebufferUpdateRequest",
                    framebuffer_update_request(false, fb).to_vec()
                ),
            ]
        );
        driver.handle(&layout((4860, 1846), None));
        driver.handle(&ServerEvent::UpdateEnd);
        assert_eq!(
            labels(&mut driver),
            ["SetDisplay(main)"],
            "a layout that shows all again asks for the main display again"
        );
        driver.handle(&layout((4860, 1846), None));
        driver.handle(&ServerEvent::UpdateEnd);
        assert!(drain(&mut driver).is_empty(), "still waiting for the Mac");
        driver.arm_without_layout(1, 1);
        let fb = Rect::new(0, 0, 4860, 1846);
        assert_eq!(
            drain(&mut driver),
            [
                (
                    "AutoFrameBufferUpdate",
                    auto_framebuffer_update(0, fb).to_vec()
                ),
                (
                    "FramebufferUpdateRequest",
                    framebuffer_update_request(false, fb).to_vec()
                ),
            ],
            "the caller's timeout arms what the last layout gave"
        );
        driver.handle(&layout((4860, 1846), None));
        driver.handle(&ServerEvent::UpdateEnd);
        assert_eq!(
            labels(&mut driver),
            ["AutoFrameBufferUpdate", "FramebufferUpdateRequest"],
            "a Mac that does not follow is asked only once"
        );
    }

    #[test]
    fn a_selection_is_armed_only_once_a_layout_names_it() {
        let mut driver = StreamDriver::new(StreamConfig {
            quality: Quality::Full,
            display: DisplayChoice::Display(3),
        });
        assert_eq!(labels(&mut driver)[2], "SetDisplay");
        driver.handle(&ServerEvent::UpdateBegin);
        driver.handle(&layout((4860, 1846), None));
        driver.handle(&ServerEvent::UpdateEnd);
        driver.set_pacing(Pacing::Behind);
        driver.pause();
        driver.resume();
        assert!(
            drain(&mut driver).is_empty(),
            "nothing was ever armed, so there is nothing to stop"
        );
        assert!(driver.awaiting_layout());
        driver.handle(&ServerEvent::UpdateBegin);
        driver.handle(&layout((1920, 1080), Some(3)));
        driver.handle(&ServerEvent::UpdateEnd);
        let fb = Rect::new(0, 0, 1920, 1080);
        assert_eq!(
            drain(&mut driver)[1..],
            [
                (
                    "AutoFrameBufferUpdate",
                    auto_framebuffer_update(16_667, fb).to_vec()
                ),
                (
                    "FramebufferUpdateRequest",
                    framebuffer_update_request(false, fb).to_vec()
                ),
            ]
        );
        driver.select_display(DisplayChoice::All);
        assert_eq!(labels(&mut driver), ["SetDisplay(all)"]);
        let paused = || {
            (
                "AutoFrameBufferUpdate",
                auto_framebuffer_update(PUSH_PAUSED, fb).to_vec(),
            )
        };
        driver.pause();
        assert_eq!(
            drain(&mut driver),
            [paused()],
            "the Mac still pushes over its old arming"
        );
        let paced = || {
            (
                "AutoFrameBufferUpdate",
                auto_framebuffer_update(16_667, fb).to_vec(),
            )
        };
        driver.resume();
        assert_eq!(
            drain(&mut driver),
            [paced()],
            "the old arming again, with no request for a picture"
        );
        driver.set_pacing(Pacing::Draining);
        assert_eq!(drain(&mut driver), [paused()]);
        driver.set_pacing(Pacing::Behind);
        assert_eq!(drain(&mut driver), [paced()]);
        driver.refresh();
        assert!(drain(&mut driver).is_empty());
        driver.handle(&layout((1920, 1080), Some(3)));
        driver.handle(&ServerEvent::UpdateEnd);
        assert!(drain(&mut driver).is_empty());
        driver.pause();
        driver.resume();
        assert!(
            drain(&mut driver).is_empty(),
            "the layout dropped the old arming, and the selection is still pending"
        );
        driver.handle(&ServerEvent::UpdateBegin);
        driver.handle(&layout((1920, 1080), Some(3)));
        driver.arm_without_layout(1, 1);
        assert!(
            drain(&mut driver).is_empty(),
            "not in the middle of an update"
        );
        driver.handle(&ServerEvent::UpdateEnd);
        assert_eq!(
            labels(&mut driver),
            ["AutoFrameBufferUpdate", "FramebufferUpdateRequest"]
        );
        driver.select_display(DisplayChoice::Display(1));
        driver.handle(&ServerEvent::UpdateBegin);
        driver.select_display(DisplayChoice::Unchanged);
        assert_eq!(labels(&mut driver), ["SetDisplay"]);
        assert!(!driver.awaiting_layout());
    }

    #[test]
    fn a_refresh_asks_for_the_whole_picture_only_while_it_is_pushed() {
        let mut driver = StreamDriver::new(StreamConfig::default());
        drain(&mut driver);
        driver.refresh();
        assert!(drain(&mut driver).is_empty(), "nothing armed yet");
        driver.handle(&layout((2940, 1846), Some(1)));
        driver.handle(&ServerEvent::UpdateEnd);
        drain(&mut driver);
        let fb = Rect::new(0, 0, 2940, 1846);
        driver.refresh();
        assert_eq!(
            drain(&mut driver),
            [(
                "FramebufferUpdateRequest",
                framebuffer_update_request(false, fb).to_vec()
            )]
        );
        driver.pause();
        drain(&mut driver);
        driver.refresh();
        assert!(drain(&mut driver).is_empty(), "paused");
        driver.resume();
        drain(&mut driver);
        driver.set_pacing(Pacing::Draining);
        drain(&mut driver);
        driver.refresh();
        assert!(drain(&mut driver).is_empty(), "draining");
    }

    #[test]
    fn watches_the_pasteboard_again_after_a_layout_off_the_console() {
        let mut driver = StreamDriver::new(StreamConfig::default());
        drain(&mut driver);
        let mut payload = layout_payload((1440, 900), None, &two_displays()[..1]);
        payload[2 + 0x0e..2 + 0x12].copy_from_slice(&0x15u32.to_be_bytes());
        let off_console = ServerEvent::Layout(Layout::parse(&payload[2..]).unwrap());
        driver.handle(&off_console);
        driver.handle(&ServerEvent::UpdateEnd);
        let sent = drain(&mut driver);
        assert_eq!(
            sent[0],
            (
                "AutoPasteboard(start)",
                client::auto_pasteboard(true).to_vec()
            )
        );
        assert_eq!(sent[2].0, "AutoFrameBufferUpdate");
        driver.handle(&ServerEvent::Resized {
            width: 1440,
            height: 900,
        });
        driver.handle(&ServerEvent::UpdateEnd);
        assert_eq!(
            labels(&mut driver),
            ["AutoFrameBufferUpdate", "FramebufferUpdateRequest"]
        );
        driver.handle(&layout((2940, 1846), Some(1)));
        driver.handle(&ServerEvent::UpdateEnd);
        assert_eq!(
            labels(&mut driver),
            ["AutoFrameBufferUpdate", "FramebufferUpdateRequest"],
            "not on the console"
        );
    }

    #[test]
    fn a_drain_stops_the_pushes_and_ends_with_a_full_request() {
        let mut driver = StreamDriver::new(StreamConfig::default());
        drain(&mut driver);
        driver.handle(&layout((2940, 1846), Some(1)));
        driver.handle(&ServerEvent::UpdateEnd);
        drain(&mut driver);
        let fb = Rect::new(0, 0, 2940, 1846);
        driver.set_pacing(Pacing::Draining);
        assert_eq!(
            drain(&mut driver),
            [(
                "AutoFrameBufferUpdate",
                auto_framebuffer_update(PUSH_PAUSED, fb).to_vec()
            )]
        );
        driver.handle(&layout((2940, 1846), Some(1)));
        driver.handle(&ServerEvent::UpdateEnd);
        assert_eq!(
            labels(&mut driver),
            ["AutoFrameBufferUpdate"],
            "no request while draining"
        );
        driver.set_pacing(Pacing::FarBehind);
        assert_eq!(
            drain(&mut driver),
            [
                (
                    "AutoFrameBufferUpdate",
                    auto_framebuffer_update(33_333, fb).to_vec()
                ),
                (
                    "FramebufferUpdateRequest",
                    framebuffer_update_request(false, fb).to_vec()
                ),
            ]
        );
        driver.set_pacing(Pacing::Draining);
        driver.pause();
        driver.set_pacing(Pacing::Immediate);
        assert_eq!(
            labels(&mut driver),
            ["AutoFrameBufferUpdate", "AutoFrameBufferUpdate"],
            "a paused session asks for nothing"
        );
    }

    #[test]
    fn selects_every_display_or_one_at_once_and_switches_quality() {
        let mut driver = StreamDriver::new(StreamConfig {
            quality: Quality::Full,
            display: DisplayChoice::All,
        });
        assert_eq!(
            drain(&mut driver)[2],
            (
                "SetDisplay(all)",
                client::set_display(DisplaySelection::All).to_vec()
            )
        );
        driver.select_display(DisplayChoice::Display(3));
        assert_eq!(
            drain(&mut driver),
            [(
                "SetDisplay",
                client::set_display(DisplaySelection::Display(3)).to_vec()
            )]
        );
        driver.set_quality(Quality::Full);
        assert!(drain(&mut driver).is_empty());
        driver.set_quality(Quality::Adaptive);
        assert_eq!(
            drain(&mut driver),
            [(
                "SetEncodings",
                Encodings::standard(Quality::Adaptive).message()
            )]
        );
        driver.arm_without_layout(1280, 800);
        assert_eq!(
            labels(&mut driver),
            [
                "SetPixelFormat",
                "AutoFrameBufferUpdate",
                "FramebufferUpdateRequest"
            ]
        );
        driver.arm_without_layout(1, 1);
        assert!(drain(&mut driver).is_empty());
    }
}
