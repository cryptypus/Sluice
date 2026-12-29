//! Open connections, from the same tables that `netstat` reads.

use crate::error::{Result, check};
use sluice_core::Protocol;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    pub pid: u32,
    pub protocol: Protocol,
    pub local: IpAddr,
    pub local_port: u16,
    /// None for UDP and for a TCP port that only listens.
    pub remote: Option<(IpAddr, u16)>,
}

const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

/// Asks for a table until the buffer is large enough. `u64` keeps it aligned.
fn table(call: impl Fn(*mut std::ffi::c_void, &mut u32) -> u32) -> Result<Vec<u64>> {
    let mut size = 32 * 1024;
    loop {
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        size = (buf.len() * 8) as u32;
        match call(buf.as_mut_ptr().cast(), &mut size) {
            ERROR_INSUFFICIENT_BUFFER => size += 4096,
            code => {
                check("Could not read the connection table", code)?;
                return Ok(buf);
            }
        }
    }
}

/// # Safety
/// `buf` must hold a table that starts with a row count and continues with
/// rows of type `T`, as the `GetExtended…Table` functions write it.
unsafe fn rows<T: Copy>(buf: &[u64]) -> Vec<T> {
    let count = buf[0] as u32 as usize;
    let offset = size_of::<u32>().next_multiple_of(align_of::<T>());
    let fits = (buf.len() * 8 - offset) / size_of::<T>();
    let first = buf.as_ptr().cast::<u8>();
    // SAFETY: the count is limited to what fits into the buffer; the rest is
    // promised by the caller.
    (0..count.min(fits)).map(|i| unsafe { first.add(offset + i * size_of::<T>()).cast::<T>().read_unaligned() }).collect()
}

fn port(n: u32) -> u16 {
    u16::from_be(n as u16)
}

pub fn open() -> Result<Vec<Open>> {
    let tcp = |family: u32| {
        table(|buf, size| {
            // SAFETY: `size` is the size of `buf` in bytes.
            unsafe { GetExtendedTcpTable(Some(buf), size, false, family, TCP_TABLE_OWNER_PID_ALL, 0) }
        })
    };
    let udp = |family: u32| {
        table(|buf, size| {
            // SAFETY: as above.
            unsafe { GetExtendedUdpTable(Some(buf), size, false, family, UDP_TABLE_OWNER_PID, 0) }
        })
    };
    const LISTEN: u32 = 2;
    const ESTABLISHED: u32 = 5;
    const CLOSE_WAIT: u32 = 8;
    let live = |state| state == LISTEN || (3..=ESTABLISHED).contains(&state) || state == CLOSE_WAIT;

    let mut all = Vec::new();
    // SAFETY: each table is read with the row type that belongs to it.
    let (tcp4, tcp6, udp4, udp6) = unsafe {
        (
            rows::<MIB_TCPROW_OWNER_PID>(&tcp(AF_INET.0.into())?),
            rows::<MIB_TCP6ROW_OWNER_PID>(&tcp(AF_INET6.0.into())?),
            rows::<MIB_UDPROW_OWNER_PID>(&udp(AF_INET.0.into())?),
            rows::<MIB_UDP6ROW_OWNER_PID>(&udp(AF_INET6.0.into())?),
        )
    };
    let v4 = |n: u32| IpAddr::from(Ipv4Addr::from(u32::from_be(n)));
    let v6 = |b: [u8; 16]| IpAddr::from(Ipv6Addr::from(b)).to_canonical();
    all.extend(tcp4.iter().filter(|r| live(r.dwState)).map(|r| Open {
        pid: r.dwOwningPid,
        protocol: Protocol::Tcp,
        local: v4(r.dwLocalAddr),
        local_port: port(r.dwLocalPort),
        remote: (r.dwState != LISTEN).then(|| (v4(r.dwRemoteAddr), port(r.dwRemotePort))),
    }));
    all.extend(tcp6.iter().filter(|r| live(r.dwState)).map(|r| Open {
        pid: r.dwOwningPid,
        protocol: Protocol::Tcp,
        local: v6(r.ucLocalAddr),
        local_port: port(r.dwLocalPort),
        remote: (r.dwState != LISTEN).then(|| (v6(r.ucRemoteAddr), port(r.dwRemotePort))),
    }));
    all.extend(udp4.iter().map(|r| Open {
        pid: r.dwOwningPid,
        protocol: Protocol::Udp,
        local: v4(r.dwLocalAddr),
        local_port: port(r.dwLocalPort),
        remote: None,
    }));
    all.extend(udp6.iter().map(|r| Open {
        pid: r.dwOwningPid,
        protocol: Protocol::Udp,
        local: v6(r.ucLocalAddr),
        local_port: port(r.dwLocalPort),
        remote: None,
    }));
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn sees_our_own_connections_on_both_families() {
        for at in ["127.0.0.1:0", "[::1]:0"] {
            let server = TcpListener::bind(at).unwrap();
            let to = server.local_addr().unwrap();
            let client = TcpStream::connect(to).unwrap();
            let from = client.local_addr().unwrap();
            let me = std::process::id();
            let all = open().unwrap();
            assert!(all.iter().any(|c| c.pid == me && c.remote.is_none() && c.local_port == to.port()));
            let ours = all.iter().find(|c| c.pid == me && c.local_port == from.port()).unwrap();
            assert_eq!((ours.local, ours.remote), (from.ip(), Some((to.ip(), to.port()))));
        }
    }
}
