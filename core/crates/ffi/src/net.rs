use std::io;
use std::net::TcpStream;
use std::time::Duration;

use socket2::{SockRef, TcpKeepalive};

// From <sys/socket.h>, which libc does not carry: the service class macOS gives Screen Sharing,
// "responsive multimedia audio/video", that Wi-Fi and the network stack schedule ahead of bulk.
#[cfg(target_vendor = "apple")]
const SO_NET_SERVICE_TYPE: libc::c_int = 0x1116;
#[cfg(target_vendor = "apple")]
const NET_SERVICE_TYPE_RV: libc::c_int = 5;

// A Mac that went away without a word, asleep or off the network, ends the session after about
// 25 s of an idle connection rather than the kernel's two hours.
const KEEPALIVE_IDLE: Duration = Duration::from_secs(10);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(5);
const KEEPALIVE_PROBES: u32 = 3;

// The receive buffer is left alone: setting it would turn off the kernel's autotuning.
pub(crate) fn configure(stream: &TcpStream, write_timeout: Duration) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(write_timeout))?;
    // Closing with a reset makes the Mac stop at once; a plain close leaves it waiting.
    let socket = SockRef::from(stream);
    socket.set_linger(Some(Duration::ZERO))?;
    socket.set_tcp_keepalive(
        &TcpKeepalive::new()
            .with_time(KEEPALIVE_IDLE)
            .with_interval(KEEPALIVE_INTERVAL)
            .with_retries(KEEPALIVE_PROBES),
    )?;
    #[cfg(target_vendor = "apple")]
    {
        // A write to a connection the Mac reset would otherwise kill the app with SIGPIPE: Rust
        // ignores the signal only in a program whose main it compiled. Elsewhere its writes pass
        // MSG_NOSIGNAL.
        set_option(stream, libc::SO_NOSIGPIPE, 1)?;
        // Only a hint; a system that does not know it changes nothing.
        let _ = set_option(stream, SO_NET_SERVICE_TYPE, NET_SERVICE_TYPE_RV);
    }
    Ok(())
}

// The first connection of a session of one's own closes as Apple's viewer closes it.
pub(crate) fn close_normally(stream: &TcpStream) {
    let _ = SockRef::from(stream).set_linger(None);
}

#[cfg(target_vendor = "apple")]
fn set_option(stream: &TcpStream, name: libc::c_int, value: libc::c_int) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    // SAFETY: an open socket, and a pointer to an int with its size, as setsockopt takes it.
    let result = unsafe {
        libc::setsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            name,
            (&raw const value).cast(),
            size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(all(test, target_vendor = "apple"))]
fn get_option(stream: &TcpStream, name: libc::c_int) -> io::Result<libc::c_int> {
    use std::os::fd::AsRawFd;
    let mut value: libc::c_int = 0;
    let mut len = size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: an open socket, and pointers to an int and its size, as getsockopt takes them.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            name,
            (&raw mut value).cast(),
            &raw mut len,
        )
    };
    if result == 0 {
        Ok(value)
    } else {
        Err(io::Error::last_os_error())
    }
}

// Android's THREAD_PRIORITY_DISPLAY, below the app's own UI and render threads.
#[cfg(target_os = "android")]
const ANDROID_DISPLAY_NICE: libc::c_int = -4;

// The reader and the decoder feed what the user sees and what the Mac waits on.
pub(crate) fn raise_thread_priority() {
    #[cfg(target_vendor = "apple")]
    // SAFETY: changes only the calling thread's own class; a failure leaves it as it was.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
    #[cfg(target_os = "android")]
    // SAFETY: changes only the calling thread's own nice value, as Process.setThreadPriority
    // does; a failure leaves it as it was.
    unsafe {
        libc::setpriority(
            libc::PRIO_PROCESS,
            libc::gettid() as libc::id_t,
            ANDROID_DISPLAY_NICE,
        );
    }
}

#[cfg(all(test, target_vendor = "apple"))]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn a_connection_is_set_up_for_screen_sharing() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        configure(&stream, Duration::from_secs(3)).unwrap();
        assert!(stream.nodelay().unwrap());
        assert_eq!(
            stream.write_timeout().unwrap(),
            Some(Duration::from_secs(3))
        );
        assert_eq!(
            SockRef::from(&stream).linger().unwrap(),
            Some(Duration::ZERO)
        );
        let socket = SockRef::from(&stream);
        assert!(socket.keepalive().unwrap());
        assert_eq!(socket.tcp_keepalive_time().unwrap(), KEEPALIVE_IDLE);
        assert_eq!(socket.tcp_keepalive_interval().unwrap(), KEEPALIVE_INTERVAL);
        assert_eq!(socket.tcp_keepalive_retries().unwrap(), KEEPALIVE_PROBES);
        assert_eq!(get_option(&stream, libc::SO_NOSIGPIPE).unwrap(), 1);
        assert_eq!(
            get_option(&stream, SO_NET_SERVICE_TYPE).unwrap(),
            NET_SERVICE_TYPE_RV
        );
        close_normally(&stream);
        assert_eq!(SockRef::from(&stream).linger().unwrap(), None);
        raise_thread_priority();
    }
}
