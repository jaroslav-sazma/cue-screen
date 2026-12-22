use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use cue_rfb::messages::SET_MODE_CONTROL;
use cue_rfb::{Phase, Session};

use crate::args::LoginOptions;
use crate::login::{self, Failure, Trace};

const LISTEN: Duration = Duration::from_secs(5);

pub fn run(options: &LoginOptions) -> Result<(), Failure> {
    let logged_in = login::log_in(options)?;
    let mut connection = logged_in.connection;
    let outcome = check_record_layer(
        &mut connection.stream,
        logged_in.session,
        &Trace(options.verbose),
    );
    drop(connection);
    println!("Closed the connection with a reset.");
    outcome
}

// Sends one harmless message in a record, then waits briefly for the Mac's records: a record
// that verifies proves the keys in that direction, and a Mac that keeps the connection open
// after reading ours accepted its integrity.
fn check_record_layer(
    stream: &mut TcpStream,
    mut session: Session,
    trace: &Trace,
) -> Result<(), Failure> {
    let record = session.encrypt_message(&SET_MODE_CONTROL)?;
    trace.sent_record("SetMode(control)", record.len());
    stream
        .write_all(&record)
        .map_err(|e| Failure::Io("could not send", e))?;
    let deadline = Instant::now() + LISTEN;
    let mut buffer = vec![0u8; 64 * 1024];
    while session.plaintext().is_empty() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            println!(
                "No record arrived within {} s; the Mac kept the connection open after ours.",
                LISTEN.as_secs()
            );
            return Ok(());
        }
        stream
            .set_read_timeout(Some(left))
            .map_err(|e| Failure::Io("could not set a timeout", e))?;
        match stream.read(&mut buffer) {
            Ok(0) => {
                println!("The Mac closed the connection after our first record.");
                return Err(cue_rfb::Error::Closed(Phase::Established).into());
            }
            Ok(read) => {
                trace.received(&buffer[..read], Phase::Established);
                session.decrypt(&buffer[..read])?;
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(e) => return Err(Failure::Io("could not receive", e)),
        }
    }
    let plaintext = session.plaintext();
    trace.note(&format!(
        "decrypted {} bytes; the first message has type {:#04x}",
        plaintext.len(),
        plaintext[0]
    ));
    match plaintext {
        [0x14, _, _, _, _, _, high, low, ..] => println!(
            "The Mac's records verify (the first holds MiscStatus {}), and it kept the connection \
             open after reading ours.",
            u16::from_be_bytes([*high, *low])
        ),
        [kind, ..] => println!(
            "The Mac's records verify (the first holds message type {kind:#04x}), and it kept the \
             connection open after reading ours."
        ),
        [] => unreachable!("the loop waits for plaintext"),
    }
    Ok(())
}
