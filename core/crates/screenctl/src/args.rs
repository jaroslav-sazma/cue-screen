use std::ffi::OsString;
use std::path::PathBuf;

use cue_rfb::{DisplayChoice, Quality, SessionChoice};

use crate::known_servers;

pub const USAGE: &str = "\
Usage: screenctl probe HOST [--user NAME] [--own-session | --console] [--port PORT]
                       [--forget-key] [--verbose]
       screenctl stream HOST [--user NAME] [--own-session | --console] [--port PORT]
                        [--forget-key] [--verbose] [--quality full|adaptive] [--display main|all|ID]
                        [--seconds N] [--switch-quality N] [--screenshot FILE.png]
                        [--record FILE]
       screenctl replay FILE [--times N]

probe logs in to Screen Sharing on the Mac HOST, starts the encrypted session, reports what the
Mac offered and closes the connection. stream logs in the same way, receives the Mac's picture
and reports what arrives and how fast until N seconds have passed or Ctrl-C. replay decodes a
recording made by stream --record and reports how fast. The password is asked for on the
terminal.

  --user NAME       the account to log in with (default: your user name here)
  --own-session     when someone else is at the Mac, log in to a session of your own (default)
  --console         when someone else is at the Mac, ask them to share their screen
  --port PORT       the Screen Sharing port (default: 5900)
  --forget-key      ignore the key pinned for HOST and pin the one it presents once the login
                    succeeds
  --verbose         print the bytes exchanged before encryption, except the credentials, and
                    only the sizes of the encrypted records
  --quality Q       full: lossless zlib (default); adaptive: Apple's tiles, refined when still
  --display D       main, all, or a display ID from the layout (default: what the Mac sends)
  --seconds N       stop after N seconds
  --switch-quality N  switch between full and adaptive every N seconds
  --screenshot F    at the end, write the picture of each display as PNG: F, or F-ID.png for
                    each display when there are several
  --record FILE     save the Mac's decrypted messages with their arrival times, for replay; the
                    file holds the screen's content
  --times N         decode the recording N times (default: 1)
";

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Probe(LoginOptions),
    Stream(StreamOptions),
    Replay(ReplayOptions),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginOptions {
    pub host: String,
    pub port: u16,
    pub user: Option<String>,
    pub session: SessionChoice,
    pub forget_key: bool,
    pub verbose: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct StreamOptions {
    pub login: LoginOptions,
    pub quality: Quality,
    pub display: DisplayChoice,
    pub seconds: Option<u64>,
    pub switch_quality: Option<u64>,
    pub screenshot: Option<PathBuf>,
    pub record: Option<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReplayOptions {
    pub file: PathBuf,
    pub times: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Probe,
    Stream,
    Replay,
}

pub fn parse(args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let args = args
        .map(|arg| {
            arg.into_string()
                .map_err(|arg| format!("the argument {arg:?} is not valid UTF-8"))
        })
        .collect::<Result<Vec<String>, String>>()?;
    let mut args = args.into_iter();
    let kind = match args.next().as_deref() {
        None | Some("-h" | "--help" | "help") => return Ok(Command::Help),
        Some("probe") => Kind::Probe,
        Some("stream") => Kind::Stream,
        Some("replay") => Kind::Replay,
        Some(other) => return Err(format!("unknown command {other:?}")),
    };
    let mut positional = None;
    let mut login = LoginOptions {
        host: String::new(),
        port: 5900,
        user: None,
        session: SessionChoice::OwnSession,
        forget_key: false,
        verbose: false,
    };
    let mut stream = StreamOptions {
        login: login.clone(),
        quality: Quality::Full,
        display: DisplayChoice::Unchanged,
        seconds: None,
        switch_quality: None,
        screenshot: None,
        record: None,
    };
    let mut times = 1;
    let mut session_set = false;
    while let Some(arg) = args.next() {
        let only = |allowed: &[Kind]| {
            if allowed.contains(&kind) {
                Ok(())
            } else {
                Err(format!("{arg} does not apply to this command"))
            }
        };
        let mut value = |what: &str| {
            args.next()
                .filter(|v| !v.is_empty() && !v.starts_with('-'))
                .ok_or_else(|| format!("{arg} needs {what}"))
        };
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--own-session" | "--console" => {
                only(&[Kind::Probe, Kind::Stream])?;
                let choice = if arg == "--console" {
                    SessionChoice::ShareConsole
                } else {
                    SessionChoice::OwnSession
                };
                if session_set && login.session != choice {
                    return Err("--own-session and --console exclude each other".to_owned());
                }
                session_set = true;
                login.session = choice;
            }
            "--forget-key" => {
                only(&[Kind::Probe, Kind::Stream])?;
                login.forget_key = true;
            }
            "--verbose" | "-v" => {
                only(&[Kind::Probe, Kind::Stream])?;
                login.verbose = true;
            }
            "--user" => {
                only(&[Kind::Probe, Kind::Stream])?;
                login.user = Some(value("a name")?);
            }
            "--port" => {
                only(&[Kind::Probe, Kind::Stream])?;
                let port = value("a number")?;
                login.port = port
                    .parse()
                    .ok()
                    .filter(|&p| p != 0)
                    .ok_or_else(|| format!("{port:?} is not a port"))?;
            }
            "--quality" => {
                only(&[Kind::Stream])?;
                stream.quality = match value("full or adaptive")?.as_str() {
                    "full" => Quality::Full,
                    "adaptive" => Quality::Adaptive,
                    other => return Err(format!("{other:?} is not a quality")),
                };
            }
            "--display" => {
                only(&[Kind::Stream])?;
                stream.display = match value("main, all or an ID")?.as_str() {
                    "main" => DisplayChoice::Main,
                    "all" => DisplayChoice::All,
                    id => DisplayChoice::Display(
                        id.parse()
                            .map_err(|_| format!("{id:?} is not a display ID"))?,
                    ),
                };
            }
            "--seconds" | "--switch-quality" => {
                only(&[Kind::Stream])?;
                let seconds = value("a number")?;
                let seconds = seconds
                    .parse()
                    .ok()
                    .filter(|&s| s > 0)
                    .ok_or_else(|| format!("{seconds:?} is not a number of seconds"))?;
                if arg == "--seconds" {
                    stream.seconds = Some(seconds);
                } else {
                    stream.switch_quality = Some(seconds);
                }
            }
            "--screenshot" => {
                only(&[Kind::Stream])?;
                stream.screenshot = Some(PathBuf::from(value("a file")?));
            }
            "--record" => {
                only(&[Kind::Stream])?;
                stream.record = Some(PathBuf::from(value("a file")?));
            }
            "--times" => {
                only(&[Kind::Replay])?;
                let n = value("a number")?;
                times = n
                    .parse()
                    .ok()
                    .filter(|&n| (1..=1000).contains(&n))
                    .ok_or_else(|| format!("{n:?} is not a number from 1 to 1000"))?;
            }
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
            other if positional.is_none() => positional = Some(other.to_owned()),
            extra => return Err(format!("unexpected argument {extra:?}")),
        }
    }
    if kind == Kind::Replay {
        let file = positional.ok_or("replay needs the FILE to decode")?;
        return Ok(Command::Replay(ReplayOptions {
            file: PathBuf::from(file),
            times,
        }));
    }
    let host = positional.ok_or("the command needs the HOST to connect to")?;
    if !known_servers::is_valid_host(&host) {
        return Err(format!("{host:?} is not a host name or address"));
    }
    login.host = host;
    if kind == Kind::Probe {
        return Ok(Command::Probe(login));
    }
    stream.login = login;
    Ok(Command::Stream(stream))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_line(line: &str) -> Result<Command, String> {
        parse(line.split_whitespace().map(OsString::from))
    }

    #[test]
    fn reads_a_probe_with_its_options() {
        let Ok(Command::Probe(options)) =
            parse_line("probe mac.local --user carol --console --port 5901 --forget-key -v")
        else {
            panic!("not a probe");
        };
        assert_eq!(
            options,
            LoginOptions {
                host: "mac.local".into(),
                port: 5901,
                user: Some("carol".into()),
                session: SessionChoice::ShareConsole,
                forget_key: true,
                verbose: true,
            }
        );
        let Ok(Command::Probe(options)) = parse_line("probe mac.local") else {
            panic!("not a probe");
        };
        assert_eq!(options.session, SessionChoice::OwnSession);
        assert_eq!(options.port, 5900);
        assert_eq!(options.user, None);
    }

    #[test]
    fn reads_a_stream_and_a_replay() {
        let Ok(Command::Stream(options)) = parse_line(
            "stream mac.local --user carol --quality adaptive --display 4 --seconds 20 \
             --switch-quality 5 \
             --screenshot shot.png --record rec.bin",
        ) else {
            panic!("not a stream");
        };
        assert_eq!(options.login.host, "mac.local");
        assert_eq!(options.login.user.as_deref(), Some("carol"));
        assert_eq!(options.quality, Quality::Adaptive);
        assert_eq!(options.display, DisplayChoice::Display(4));
        assert_eq!(options.seconds, Some(20));
        assert_eq!(options.switch_quality, Some(5));
        assert_eq!(options.screenshot, Some(PathBuf::from("shot.png")));
        assert_eq!(options.record, Some(PathBuf::from("rec.bin")));
        let Ok(Command::Stream(options)) = parse_line("stream mac --display main") else {
            panic!("not a stream");
        };
        assert_eq!(options.display, DisplayChoice::Main);
        assert_eq!(options.quality, Quality::Full);
        assert_eq!(options.seconds, None);
        assert_eq!(
            parse_line("replay rec.bin --times 3"),
            Ok(Command::Replay(ReplayOptions {
                file: PathBuf::from("rec.bin"),
                times: 3
            }))
        );
    }

    #[test]
    fn refuses_what_it_does_not_understand() {
        assert_eq!(parse_line(""), Ok(Command::Help));
        assert_eq!(parse_line("probe mac --help"), Ok(Command::Help));
        assert!(parse_line("probe").is_err());
        assert!(parse_line("probe mac other").is_err());
        assert!(parse_line("probe mac --console --own-session").is_err());
        assert!(parse_line("probe mac --port 0").is_err());
        assert!(parse_line("probe mac --port 70000").is_err());
        assert!(parse_line("probe mac --user").is_err());
        assert!(parse_line("probe mac --user --console").is_err());
        assert!(parse_line("probe #mac").is_err());
        assert!(
            parse(
                ["probe", "mac\nother 1 SHA256:00"]
                    .map(OsString::from)
                    .into_iter()
            )
            .is_err()
        );
        assert!(parse_line("probe mac --password x").is_err());
        assert!(parse_line("probe mac --quality full").is_err());
        assert!(parse_line("stream mac --quality best").is_err());
        assert!(parse_line("stream mac --display left").is_err());
        assert!(parse_line("stream mac --seconds 0").is_err());
        assert!(parse_line("stream mac --times 2").is_err());
        assert!(parse_line("replay").is_err());
        assert!(parse_line("replay rec --times 0").is_err());
        assert!(parse_line("replay rec --user carol").is_err());
        assert!(parse_line("connect mac").is_err());
    }

    #[test]
    fn refuses_arguments_that_are_not_utf8() {
        use std::os::unix::ffi::OsStringExt;
        let args = [
            OsString::from("probe"),
            OsString::from_vec(vec![b'm', 0xff]),
        ];
        assert!(parse(args.into_iter()).is_err());
    }
}
