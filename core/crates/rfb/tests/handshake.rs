mod support;

use cue_rfb::messages::{
    AUTO_PASTEBOARD_START, SET_ENCRYPTION_INBOUND, SET_ENCRYPTION_REKEY, SET_MODE_CONTROL,
    VIEWER_INFO,
};
use cue_rfb::{
    Config, Connector, Credentials, Error, Event, Fingerprint, Phase, Progress, ServerInit,
    SessionChoice, SessionCommand, SessionPrompt,
};
use support::{
    FakeMac, LIVE_WRONG_PASSWORD, TestRng, USER, connector, drain, live_acknowledgement, prompt,
    server_init, vector,
};
use zeroize::Zeroizing;

const KEY_REQUEST: [u8; 15] = [0x21, 0, 0, 0, 10, 1, 0, b'R', b'S', b'A', b'1', 0, 0, 0, 0];
const MISC_STATUS_HEARTBEAT: [u8; 8] = [0x14, 0, 0, 4, 0, 1, 0, 4];

fn bytes(outputs: &[cue_rfb::Output]) -> Vec<&[u8]> {
    outputs.iter().map(|o| o.bytes.as_slice()).collect()
}

fn events(connector: &mut Connector<TestRng>) -> Vec<Event> {
    std::iter::from_fn(|| connector.poll_event()).collect()
}

// Runs the login up to and including ClientInit.
fn log_in(c: &mut Connector<TestRng>, mac: &mut FakeMac) {
    assert_eq!(c.feed(b"RFB 003.889\n").unwrap(), Progress::Continue);
    assert_eq!(bytes(&drain(c)), [b"RFB 003.889\n".as_slice()]);
    c.feed(&[4, 30, 33, 36, 35]).unwrap();
    assert_eq!(bytes(&drain(c)), [KEY_REQUEST.as_slice()]);
    c.feed(&mac.key_answer()).unwrap();
    let identity = drain(c);
    assert_eq!(identity.len(), 1);
    assert_eq!(mac.identity(&identity[0].bytes), USER);
    c.feed(&mac.challenge()).unwrap();
    let proof = drain(c);
    assert_eq!(proof.len(), 1);
    let answer = mac
        .proof(&proof[0].bytes)
        .expect("the client proves the password");
    c.feed(&answer).unwrap();
    assert!(drain(c).is_empty());
    assert_eq!(c.phase(), Phase::SecurityResult);
    c.feed(&[0, 0, 0, 0]).unwrap();
    assert_eq!(bytes(&drain(c)), [[0xc1].as_slice()]);
}

fn assert_prelude(c: &mut Connector<TestRng>) {
    assert_eq!(
        bytes(&drain(c)),
        [
            VIEWER_INFO.as_slice(),
            SET_MODE_CONTROL.as_slice(),
            AUTO_PASTEBOARD_START.as_slice(),
            SET_ENCRYPTION_REKEY.as_slice(),
        ]
    );
}

fn start_encryption(c: &mut Connector<TestRng>, mac: &FakeMac, extra: &[u8]) {
    let mut wire = mac.rekey();
    wire.extend_from_slice(extra);
    assert_eq!(c.feed(&wire).unwrap(), Progress::Established);
    assert_eq!(bytes(&drain(c)), [SET_ENCRYPTION_INBOUND.as_slice()]);
}

#[test]
fn logs_in_to_the_console_user_and_starts_the_record_layer() {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::OwnSession, 1);
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x52)).unwrap();
    assert_prelude(&mut c);
    assert_eq!(c.phase(), Phase::Rekey);
    // The Mac's first records arrive in the same read as the rekey.
    start_encryption(&mut c, &mac, &vector("rec_wire"));

    let seen = events(&mut c);
    assert!(matches!(&seen[0], Event::SecurityTypes(t) if t == &[30, 33, 36, 35]));
    assert!(matches!(seen[1], Event::ServerKey(f) if f == Fingerprint::of_der(&mac.der())));
    assert!(matches!(seen[2], Event::ServerVerified));
    assert!(matches!(&seen[3], Event::ServerInit(i) if i.width == 2940 && i.name == "Studio Mac"));
    assert!(matches!(
        seen[4],
        Event::EncryptionStarted { generation: 1 }
    ));
    assert_eq!(seen.len(), 5);
    assert_eq!(c.fingerprint(), Some(Fingerprint::of_der(&mac.der())));
    assert!(c.server_init().unwrap().flags.control_privilege());

    let mut session = c.finish().unwrap();
    let mut expected = MISC_STATUS_HEARTBEAT.to_vec();
    expected.extend(0..100u8);
    assert_eq!(session.plaintext(), expected.as_slice());
    session.consume(expected.len()).unwrap();
    // Both directions start from the same key and IV, so the first message the client seals
    // is the Mac's first record of the vectors, byte for byte.
    let first = 2 + u16::from_be_bytes([vector("rec_wire")[0], vector("rec_wire")[1]]) as usize;
    let sealed = session.encrypt_message(&MISC_STATUS_HEARTBEAT).unwrap();
    assert_eq!(sealed, vector("rec_wire")[..first]);
}

#[test]
fn steps_over_bell_and_misc_status_before_the_rekey() {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::OwnSession, 2);
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x12)).unwrap();
    assert_prelude(&mut c);
    let mut wire = vec![0x02];
    wire.extend_from_slice(&[0x14, 0, 0, 4, 0, 1, 0, 2]);
    wire.extend_from_slice(&[0, 0, 0, 0]);
    c.feed(&wire).unwrap();
    start_encryption(&mut c, &mac, &[]);
    let seen = events(&mut c);
    assert!(seen.iter().any(|e| matches!(e, Event::Bell)));
    assert!(seen.iter().any(|e| matches!(e, Event::MiscStatus(Some(2)))));
}

#[test]
fn shares_the_console_after_the_mac_acknowledges() {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::ShareConsole, 3);
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x56)).unwrap();
    assert!(drain(&mut c).is_empty());
    c.feed(&prompt(0b101, "carol")).unwrap();
    let reply = drain(&mut c);
    let mut expected = vec![0, 72, 0, 2, 0, 0, 0, 0, 0, 0];
    expected.extend_from_slice(b"carol");
    expected.resize(74, 0);
    assert_eq!(bytes(&reply), [expected.as_slice()]);
    assert_eq!(c.phase(), Phase::SessionAnswer);
    c.feed(&live_acknowledgement()).unwrap();
    assert_prelude(&mut c);
    start_encryption(&mut c, &mac, &[]);
    let seen = events(&mut c);
    assert!(seen.iter().any(|e| matches!(e, Event::SessionPrompt(p)
        if p.console_user().as_deref() == Some("carol") && p.offers(SessionCommand::OwnSession))));
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::SessionRequested(SessionCommand::ShareConsole)))
    );
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::SessionAccepted { word: 1 }))
    );
}

#[test]
fn takes_exactly_the_framed_acknowledgement() {
    for split in [1, 2, 81, 82] {
        let mut mac = FakeMac::new();
        let mut c = connector(SessionChoice::ShareConsole, 50);
        log_in(&mut c, &mut mac);
        c.feed(&server_init(0x56)).unwrap();
        c.feed(&prompt(1, "carol")).unwrap();
        drain(&mut c);
        let mut wire = live_acknowledgement();
        wire.push(0x02);
        wire.extend_from_slice(&mac.rekey());
        c.feed(&wire[..split]).unwrap();
        if split < 82 {
            assert_eq!(c.phase(), Phase::SessionAnswer, "split {split}");
            assert!(drain(&mut c).is_empty());
        }
        assert_eq!(c.feed(&wire[split..]).unwrap(), Progress::Established);
        let seen = events(&mut c);
        assert!(
            seen.iter().any(|e| matches!(e, Event::Bell)),
            "split {split}"
        );
    }
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::ShareConsole, 51);
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x56)).unwrap();
    c.feed(&prompt(1, "carol")).unwrap();
    assert!(matches!(c.feed(&[0x10, 0]), Err(Error::Protocol(_))));
}

#[test]
fn asks_only_for_a_session_the_prompt_offers() {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::OwnSession, 52);
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x56)).unwrap();
    let result = c.feed(&prompt(0b001, "carol"));
    assert!(
        matches!(
            result,
            Err(Error::SessionNotOffered(SessionCommand::OwnSession))
        ),
        "{result:?}"
    );
    assert!(drain(&mut c).is_empty());
    assert!(c.reconnect().is_err());

    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::ShareConsole, 53);
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x56)).unwrap();
    let result = c.feed(&prompt(0b100, "carol"));
    assert!(
        matches!(
            result,
            Err(Error::SessionNotOffered(SessionCommand::ShareConsole))
        ),
        "{result:?}"
    );
    assert!(drain(&mut c).is_empty());
}

#[test]
fn a_declined_share_is_a_refused_session() {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::ShareConsole, 4);
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x56)).unwrap();
    c.feed(&prompt(1, "carol")).unwrap();
    drain(&mut c);
    assert!(matches!(c.closed(), Error::SessionRefused));
    assert!(matches!(c.feed(&[0]), Err(Error::Failed)));
}

#[test]
fn logs_in_again_on_a_new_connection_before_asking_for_an_own_session() {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::OwnSession, 5);
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x56)).unwrap();
    assert_eq!(
        c.feed(&prompt(0b101, "carol")).unwrap(),
        Progress::Reconnect
    );
    assert!(drain(&mut c).is_empty());

    let mut c = c.reconnect().unwrap();
    assert_eq!(c.phase(), Phase::Version);
    let mut mac = FakeMac::new();
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x56)).unwrap();
    assert_eq!(c.feed(&prompt(0b101, "carol")).unwrap(), Progress::Continue);
    let reply = drain(&mut c);
    assert_eq!(reply.len(), 1);
    let reply = &reply[0];
    assert!(reply.sensitive);
    assert_eq!(reply.bytes.len(), 202);
    assert_eq!(&reply.bytes[..10], &[0, 200, 0, 2, 0, 0, 0, 0, 2, 0]);
    assert!(reply.bytes[10..0x4a].iter().all(|&b| b == 0));
    assert_eq!(
        mac.decrypt_session_field(&reply.bytes[0x4a..0x8a]),
        USER.as_bytes()
    );
    assert_eq!(
        mac.decrypt_session_field(&reply.bytes[0x8a..0xca]),
        vector("srp_password")
    );
    c.feed(&live_acknowledgement()).unwrap();
    assert_prelude(&mut c);
    start_encryption(&mut c, &mac, &[]);
}

#[test]
fn the_second_connection_must_present_the_same_key() {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::OwnSession, 6);
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x56)).unwrap();
    c.feed(&prompt(0b101, "carol")).unwrap();
    let mut c = c.reconnect().unwrap();
    c.feed(b"RFB 003.889\n").unwrap();
    c.feed(&[2, 33, 36]).unwrap();
    drain(&mut c);
    let mut answer = mac.key_answer();
    let inside_the_modulus = answer.len() / 2;
    answer[inside_the_modulus] ^= 0x01;
    let result = c.feed(&answer);
    assert!(
        matches!(result, Err(Error::PinnedKeyMismatch { .. })),
        "{result:?}"
    );
    assert!(
        drain(&mut c).is_empty(),
        "the user name never goes to another key"
    );
}

#[test]
fn only_a_waiting_connector_reconnects() {
    let c = connector(SessionChoice::OwnSession, 7);
    assert!(matches!(c.reconnect(), Err(Error::InvalidInput(_))));
}

#[test]
fn refuses_a_server_whose_proof_does_not_verify() {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::OwnSession, 8);
    c.feed(b"RFB 003.889\n").unwrap();
    c.feed(&[2, 33, 36]).unwrap();
    c.feed(&mac.key_answer()).unwrap();
    c.feed(&mac.challenge()).unwrap();
    let proof = drain(&mut c).pop().unwrap();
    let mut answer = mac.proof(&proof.bytes).unwrap();
    answer[20] ^= 0x80;
    assert!(matches!(
        c.feed(&answer),
        Err(Error::ServerNotAuthenticated)
    ));
    assert!(matches!(c.feed(&[0, 0, 0, 0]), Err(Error::Failed)));
    assert!(drain(&mut c).is_empty());
}

fn up_to_the_proof(seed: u64) -> (Connector<TestRng>, Vec<u8>) {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::OwnSession, seed);
    c.feed(b"RFB 003.889\n").unwrap();
    c.feed(&[2, 33, 36]).unwrap();
    c.feed(&mac.key_answer()).unwrap();
    c.feed(&mac.challenge()).unwrap();
    let proof = drain(&mut c).pop().unwrap();
    let answer = mac.proof(&proof.bytes).unwrap();
    (c, answer)
}

#[test]
fn tells_a_refused_login_from_a_refused_permission() {
    let (mut c, _) = up_to_the_proof(9);
    assert!(matches!(
        c.feed(&LIVE_WRONG_PASSWORD),
        Err(Error::AuthenticationFailed)
    ));

    let (mut c, _) = up_to_the_proof(9);
    for byte in &LIVE_WRONG_PASSWORD[..9] {
        c.feed(&[*byte]).unwrap();
    }
    assert!(matches!(
        c.feed(&LIVE_WRONG_PASSWORD[9..]),
        Err(Error::AuthenticationFailed)
    ));

    let (mut c, _) = up_to_the_proof(10);
    assert!(matches!(
        c.feed(&[0, 0, 0, 0]),
        Err(Error::ServerNotAuthenticated)
    ));

    let (mut c, answer) = up_to_the_proof(11);
    c.feed(&answer).unwrap();
    assert!(matches!(c.feed(&[0, 0, 0, 1]), Err(Error::AccessDenied)));
}

#[test]
fn a_wrong_password_does_not_prove_itself() {
    let mut mac = FakeMac::new();
    let config = Config {
        credentials: Credentials::new(USER, Zeroizing::new("wrong".to_owned())),
        session: SessionChoice::OwnSession,
        pinned_key: None,
    };
    let mut c = Connector::new(config, TestRng::new(12)).unwrap();
    c.feed(b"RFB 003.889\n").unwrap();
    c.feed(&[2, 33, 36]).unwrap();
    c.feed(&mac.key_answer()).unwrap();
    c.feed(&mac.challenge()).unwrap();
    let proof = drain(&mut c).pop().unwrap();
    assert!(mac.proof(&proof.bytes).is_err());
}

#[test]
fn checks_the_pin_before_the_user_name_leaves() {
    let mac = FakeMac::new();
    let config = Config {
        credentials: Credentials::new(USER, Zeroizing::new(String::new())),
        session: SessionChoice::OwnSession,
        pinned_key: Some(Fingerprint::of_der(b"another key")),
    };
    let mut c = Connector::new(config, TestRng::new(13)).unwrap();
    c.feed(b"RFB 003.889\n").unwrap();
    c.feed(&[2, 33, 36]).unwrap();
    drain(&mut c);
    let result = c.feed(&mac.key_answer());
    let presented = Fingerprint::of_der(&mac.der());
    assert!(
        matches!(result, Err(Error::PinnedKeyMismatch { offered, .. }) if offered == presented)
    );
    assert!(drain(&mut c).is_empty());

    let config = Config {
        credentials: Credentials::new(USER, Zeroizing::new(String::new())),
        session: SessionChoice::OwnSession,
        pinned_key: Some(Fingerprint::of_der(&mac.der())),
    };
    let mut c = Connector::new(config, TestRng::new(14)).unwrap();
    c.feed(b"RFB 003.889\n").unwrap();
    c.feed(&[2, 33, 36]).unwrap();
    c.feed(&mac.key_answer()).unwrap();
    assert_eq!(c.phase(), Phase::Challenge);
}

#[test]
fn accepts_only_type_33_with_srp() {
    for offered in [
        &[30u8, 36, 35][..],
        &[30, 33, 35],
        &[2],
        &[30, 31, 32, 34, 35],
    ] {
        let mut c = connector(SessionChoice::OwnSession, 15);
        c.feed(b"RFB 003.889\n").unwrap();
        drain(&mut c);
        let mut wire = vec![offered.len() as u8];
        wire.extend_from_slice(offered);
        let result = c.feed(&wire);
        assert!(
            matches!(&result, Err(Error::UnsupportedSecurity { offered: o }) if o == offered),
            "{result:?}"
        );
        assert!(drain(&mut c).is_empty());
    }
    let mut c = connector(SessionChoice::OwnSession, 16);
    c.feed(b"RFB 003.889\n").unwrap();
    let mut wire = vec![0, 0, 0, 0, 9];
    wire.extend_from_slice(b"Too many!");
    assert!(matches!(c.feed(&wire), Err(Error::ServerRefused(r)) if r == "Too many!"));

    let mut c = connector(SessionChoice::OwnSession, 16);
    c.feed(b"RFB 003.889\n").unwrap();
    let mut wire = vec![0, 0, 0, 0, 6];
    wire.extend_from_slice(b"\x1b]0;x\x07");
    let message = c.feed(&wire).unwrap_err().to_string();
    assert!(!message.chars().any(char::is_control), "{message:?}");
}

#[test]
fn refuses_a_server_that_is_not_apples() {
    for banner in [&b"RFB 003.008\n"[..], b"SSH-2.0-Open", b"HTTP"] {
        let mut c = connector(SessionChoice::OwnSession, 17);
        assert!(
            matches!(c.feed(banner), Err(Error::UnsupportedServer(_))),
            "{banner:?}"
        );
    }
}

#[test]
fn refuses_parameters_outside_the_documented_ones() {
    let mac = FakeMac::new();
    for challenge in [
        mac.challenge_with(1_000_001, &vector("srp_N")),
        mac.challenge_with(0, &vector("srp_N")),
        {
            let mut other = vector("srp_N");
            other[300] ^= 1;
            mac.challenge_with(1000, &other)
        },
    ] {
        let mut c = connector(SessionChoice::OwnSession, 18);
        c.feed(b"RFB 003.889\n").unwrap();
        c.feed(&[2, 33, 36]).unwrap();
        c.feed(&mac.key_answer()).unwrap();
        drain(&mut c);
        assert!(matches!(c.feed(&challenge), Err(Error::Protocol(_))));
        assert!(drain(&mut c).is_empty());
    }
}

#[test]
fn refuses_anything_but_the_one_rekey_before_encryption() {
    let cases: [&[u8]; 4] = [
        &[0, 0, 0, 2],
        &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 6],
        &[0x1f, 0, 0, 0],
        &[0x14, 0, 0xff, 0xff],
    ];
    for case in cases {
        let mut mac = FakeMac::new();
        let mut c = connector(SessionChoice::OwnSession, 19);
        log_in(&mut c, &mut mac);
        c.feed(&server_init(0x12)).unwrap();
        drain(&mut c);
        assert!(matches!(c.feed(case), Err(Error::Protocol(_))), "{case:?}");
    }
}

#[test]
fn refuses_a_rekey_with_a_position_or_another_generation() {
    for (rectangle, generation) in [([0, 0, 0, 0, 0, 1, 0, 0], 1), ([0; 8], 2), ([0; 8], 0)] {
        let mut mac = FakeMac::new();
        let mut c = connector(SessionChoice::OwnSession, 54);
        log_in(&mut c, &mut mac);
        c.feed(&server_init(0x12)).unwrap();
        drain(&mut c);
        let result = c.feed(&mac.rekey_with(rectangle, generation));
        assert!(matches!(result, Err(Error::Protocol(_))), "{generation}");
        assert!(drain(&mut c).is_empty());
    }
}

#[test]
fn refuses_records_that_fail_right_after_the_rekey() {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::OwnSession, 20);
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x12)).unwrap();
    drain(&mut c);
    let mut wire = mac.rekey();
    let mut records = vector("rec_wire");
    records[10] ^= 1;
    wire.extend_from_slice(&records);
    assert!(matches!(c.feed(&wire), Err(Error::Protocol(_))));
}

#[test]
fn the_session_is_taken_only_when_everything_is_written() {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::OwnSession, 21);
    log_in(&mut c, &mut mac);
    c.feed(&server_init(0x12)).unwrap();
    drain(&mut c);
    c.feed(&mac.rekey()).unwrap();
    assert!(matches!(c.finish(), Err(Error::InvalidInput(_))));
    assert!(matches!(
        connector(SessionChoice::OwnSession, 22).finish(),
        Err(Error::InvalidInput(_))
    ));
}

// Runs a console share with the Mac's bytes cut into pieces of 1 to `largest` bytes and returns
// what the client sent, the events and the plaintext.
fn split_handshake(largest: usize) -> (Vec<Vec<u8>>, Vec<String>, Vec<u8>) {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::ShareConsole, 23);
    let mut rng = TestRng::new(24);
    let mut sent = Vec::new();
    let mut feed = |c: &mut Connector<TestRng>, wire: &[u8]| {
        let mut at = 0;
        while at < wire.len() {
            let len = (1 + rng.below(largest)).min(wire.len() - at);
            c.feed(&wire[at..at + len]).unwrap();
            at += len;
        }
    };
    feed(&mut c, b"RFB 003.889\n");
    feed(&mut c, &[4, 30, 33, 36, 35]);
    feed(&mut c, &mac.key_answer());
    sent.extend(drain(&mut c).into_iter().map(|o| o.bytes.clone()));
    feed(&mut c, &mac.challenge());
    let proof = drain(&mut c).pop().unwrap();
    let mut wire = mac.proof(&proof.bytes).unwrap();
    wire.extend_from_slice(&[0, 0, 0, 0]);
    wire.extend_from_slice(&server_init(0x56));
    wire.extend_from_slice(&prompt(1, "carol"));
    feed(&mut c, &wire);
    assert_eq!(c.phase(), Phase::SessionAnswer);
    let mut wire = live_acknowledgement();
    wire.extend_from_slice(&MISC_STATUS_HEARTBEAT);
    wire.extend_from_slice(&mac.rekey());
    wire.extend_from_slice(&vector("rec_wire"));
    feed(&mut c, &wire);
    assert_eq!(c.phase(), Phase::Established);
    sent.extend(drain(&mut c).into_iter().map(|o| o.bytes.clone()));
    let seen = events(&mut c).iter().map(|e| format!("{e:?}")).collect();
    let session = c.finish().unwrap();
    (sent, seen, session.plaintext().to_vec())
}

#[test]
fn the_whole_handshake_survives_any_split_of_the_input() {
    let whole = split_handshake(usize::MAX);
    assert_eq!(whole.0.last().unwrap().as_slice(), SET_ENCRYPTION_INBOUND);
    assert!(whole.1.iter().any(|e| e == "SessionAccepted { word: 1 }"));
    assert!(whole.1.iter().any(|e| e == "MiscStatus(Some(4))"));
    assert_eq!(whole.2.len(), MISC_STATUS_HEARTBEAT.len() + 100);
    for largest in [1, 2, 7] {
        assert_eq!(
            split_handshake(largest),
            whole,
            "pieces of up to {largest} bytes"
        );
    }
}

#[test]
fn caps_every_length_the_mac_declares() {
    let mut c = connector(SessionChoice::OwnSession, 25);
    c.feed(b"RFB 003.889\n").unwrap();
    c.feed(&[2, 33, 36]).unwrap();
    assert!(matches!(
        c.feed(&[0xff, 0xff, 0xff, 0xff]),
        Err(Error::Protocol(_))
    ));

    let mut c = connector(SessionChoice::OwnSession, 26);
    c.feed(b"RFB 003.889\n").unwrap();
    assert!(matches!(
        c.feed(&[0, 0xff, 0xff, 0xff, 0xff]),
        Err(Error::Protocol(_))
    ));

    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::OwnSession, 27);
    log_in(&mut c, &mut mac);
    let mut init = server_init(0x12)[..20].to_vec();
    init.extend_from_slice(&u32::MAX.to_be_bytes());
    assert!(matches!(c.feed(&init), Err(Error::Protocol(_))));
}

#[test]
fn credentials_that_cannot_be_sent_are_refused_early() {
    let config = |user: &str| Config {
        credentials: Credentials::new(user, Zeroizing::new("pw".to_owned())),
        session: SessionChoice::OwnSession,
        pinned_key: None,
    };
    assert!(Connector::new(config(""), TestRng::new(28)).is_err());
    assert!(Connector::new(config(&"u".repeat(235)), TestRng::new(28)).is_err());
    assert!(Connector::new(config(&"u".repeat(234)), TestRng::new(28)).is_ok());
    let debug = format!("{:?}", config("dave"));
    assert!(debug.contains("dave") && !debug.contains("pw"));
}

#[test]
fn parsers_take_mutated_input_without_panicking() {
    let mut rng = TestRng::new(29);
    let init = server_init(0x56);
    let console = prompt(0b101, "carol");
    let key = Fingerprint::of_der(b"key").to_string();
    for _ in 0..3000 {
        let _ = ServerInit::parse(&rng.mutate(&init));
        let mutated = rng.mutate(&console);
        if let Ok(bytes) = <[u8; 76]>::try_from(mutated.as_slice()) {
            let _ = SessionPrompt::parse(&bytes);
        }
        let mutated = rng.mutate(key.as_bytes());
        if let Ok(text) = std::str::from_utf8(&mutated) {
            let _ = text.parse::<Fingerprint>();
        }
    }
}

// Drives a console share with the Mac's valid messages and replaces the one at `step` with a
// mutated copy. Once a feed fails, every later one must fail too.
fn handshake_with_one_mutation(rng: &mut TestRng, step: usize, seed: u64) {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::ShareConsole, seed);
    let mut failed = false;
    for index in 0..10 {
        let valid = match index {
            0 => b"RFB 003.889\n".to_vec(),
            1 => vec![4, 30, 33, 36, 35],
            2 => mac.key_answer(),
            3 => mac.challenge(),
            4 => drain(&mut c)
                .into_iter()
                .find(|o| o.label == "the SRP proof")
                .and_then(|proof| mac.proof(&proof.bytes).ok())
                .unwrap_or(LIVE_WRONG_PASSWORD.to_vec()),
            5 => vec![0, 0, 0, 0],
            6 => server_init(0x56),
            7 => prompt(1, "carol"),
            8 => live_acknowledgement(),
            _ if mac.session_key.is_some() => {
                let mut wire = mac.rekey();
                wire.extend_from_slice(&vector("rec_wire"));
                wire
            }
            _ => vector("rec_wire"),
        };
        let wire = if index == step {
            rng.mutate(&valid)
        } else {
            valid
        };
        let result = c.feed(&wire);
        if index < step {
            assert!(result.is_ok(), "valid step {index}: {result:?}");
        }
        if failed {
            assert!(matches!(result, Err(Error::Failed)), "step {step}");
        }
        failed |= result.is_err();
        if index != 3 {
            drain(&mut c);
        }
    }
    let _ = events(&mut c);
}

#[test]
fn every_phase_survives_mutated_messages() {
    let mut rng = TestRng::new(30);
    for round in 0..80u64 {
        handshake_with_one_mutation(&mut rng, (round % 10) as usize, 100 + round);
    }
}

#[test]
fn a_session_survives_mutated_records() {
    let mut rng = TestRng::new(33);
    for round in 0..32 {
        let mut mac = FakeMac::new();
        let mut c = connector(SessionChoice::OwnSession, 40 + round);
        log_in(&mut c, &mut mac);
        c.feed(&server_init(0x12)).unwrap();
        drain(&mut c);
        start_encryption(&mut c, &mac, &[]);
        let mut session = c.finish().unwrap();
        let wire = rng.mutate(&vector("rec_wire"));
        if session.decrypt(&wire).is_err() {
            assert!(session.is_failed());
            assert!(matches!(session.decrypt(&[]), Err(Error::Failed)));
        }
        let _ = session.decrypt(&rng.mutate(&vector("rec_wire")));
    }
}
