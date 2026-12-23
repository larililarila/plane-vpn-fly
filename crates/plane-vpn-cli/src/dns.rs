//! Minimal DNS-over-UDP packet helpers used by `plane-vpn tunnel-test`.
//!
//! The test crafts a real DNS A query as a raw IPv4/UDP packet, sends it
//! through the WireGuard tunnel and verifies the decrypted DNS reply arrives
//! back through the tunnel.

use std::net::Ipv4Addr;

/// Build a DNS query (A record, recursion desired) for `domain`.
pub fn build_dns_query(txid: u16, domain: &str) -> Result<Vec<u8>, String> {
    let name = domain.trim().trim_end_matches('.');
    if name.is_empty() {
        return Err("пустое доменное имя".to_string());
    }
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&txid.to_be_bytes());
    out.extend_from_slice(&0x0100u16.to_be_bytes()); // standard query, RD
    out.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // ANCOUNT, NSCOUNT, ARCOUNT
    for label in name.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(format!("некорректное доменное имя: {domain}"));
        }
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    out.extend_from_slice(&1u16.to_be_bytes()); // QTYPE = A
    out.extend_from_slice(&1u16.to_be_bytes()); // QCLASS = IN
    Ok(out)
}

/// Wrap `payload` into an IPv4/UDP packet with correct IPv4 and UDP checksums.
pub fn build_udp_ipv4_packet(
    src: Ipv4Addr,
    dst: Ipv4Addr,
    src_port: u16,
    dst_port: u16,
    payload: &[u8],
) -> Vec<u8> {
    let udp_len = 8 + payload.len();
    let total_len = 20 + udp_len;
    let mut packet = vec![0u8; total_len];
    packet[0] = 0x45; // IPv4, IHL 5
    packet[1] = 0x00;
    packet[2..4].copy_from_slice(&(total_len as u16).to_be_bytes());
    packet[4..6].copy_from_slice(&0x1337u16.to_be_bytes());
    packet[6..8].copy_from_slice(&0x4000u16.to_be_bytes()); // DF
    packet[8] = 64; // TTL
    packet[9] = 17; // UDP
    packet[12..16].copy_from_slice(&src.octets());
    packet[16..20].copy_from_slice(&dst.octets());
    let ip_checksum = checksum(&packet[..20]);
    packet[10..12].copy_from_slice(&ip_checksum.to_be_bytes());

    packet[20..22].copy_from_slice(&src_port.to_be_bytes());
    packet[22..24].copy_from_slice(&dst_port.to_be_bytes());
    packet[24..26].copy_from_slice(&(udp_len as u16).to_be_bytes());
    // UDP checksum is computed with a pseudo header.
    packet[28..].copy_from_slice(payload);

    let mut pseudo = Vec::with_capacity(12 + udp_len);
    pseudo.extend_from_slice(&src.octets());
    pseudo.extend_from_slice(&dst.octets());
    pseudo.push(0);
    pseudo.push(17);
    pseudo.extend_from_slice(&(udp_len as u16).to_be_bytes());
    pseudo.extend_from_slice(&packet[20..]);
    let mut udp_checksum = checksum(&pseudo);
    if udp_checksum == 0 {
        udp_checksum = 0xffff;
    }
    packet[26..28].copy_from_slice(&udp_checksum.to_be_bytes());
    packet
}

/// One's complement checksum as used by IPv4 and UDP.
fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut chunks = data.chunks_exact(2);
    for chunk in &mut chunks {
        sum += u16::from_be_bytes([chunk[0], chunk[1]]) as u32;
    }
    if let [last] = chunks.remainder() {
        sum += (*last as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

/// Parsed DNS reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsReply {
    pub txid: u16,
    pub rcode: u8,
    pub addresses: Vec<Ipv4Addr>,
}

/// Inspect an IP packet. Returns the parsed DNS reply if the packet is an
/// IPv4/UDP DNS response from `dns_server:53` to `client_port`.
pub fn parse_dns_reply(packet: &[u8], client_port: u16, dns_server: Ipv4Addr) -> Option<DnsReply> {
    if packet.len() < 28 || packet[0] >> 4 != 4 {
        return None;
    }
    let ihl = ((packet[0] & 0x0f) as usize) * 4;
    if ihl < 20 || packet.len() < ihl + 8 || packet[9] != 17 {
        return None;
    }
    let total_len = u16::from_be_bytes([packet[2], packet[3]]) as usize;
    if total_len < ihl + 8 || total_len > packet.len() {
        return None;
    }
    let source = Ipv4Addr::new(packet[12], packet[13], packet[14], packet[15]);
    if source != dns_server {
        return None;
    }
    let udp = &packet[ihl..total_len];
    let source_port = u16::from_be_bytes([udp[0], udp[1]]);
    let dest_port = u16::from_be_bytes([udp[2], udp[3]]);
    if source_port != 53 || dest_port != client_port {
        return None;
    }
    let dns = &udp[8..];
    if dns.len() < 12 {
        return None;
    }
    let txid = u16::from_be_bytes([dns[0], dns[1]]);
    let flags = u16::from_be_bytes([dns[2], dns[3]]);
    if flags & 0x8000 == 0 {
        return None; // not a response
    }
    let rcode = (flags & 0x000f) as u8;
    let qdcount = u16::from_be_bytes([dns[4], dns[5]]) as usize;
    let ancount = u16::from_be_bytes([dns[6], dns[7]]) as usize;

    let mut pos = 12usize;
    for _ in 0..qdcount {
        pos = skip_name(dns, pos)?;
        if pos + 4 > dns.len() {
            return None;
        }
        pos += 4;
    }
    let mut addresses = Vec::new();
    for _ in 0..ancount {
        pos = skip_name(dns, pos)?;
        if pos + 10 > dns.len() {
            return None;
        }
        let rtype = u16::from_be_bytes([dns[pos], dns[pos + 1]]);
        let class = u16::from_be_bytes([dns[pos + 2], dns[pos + 3]]);
        let rdlen = u16::from_be_bytes([dns[pos + 8], dns[pos + 9]]) as usize;
        pos += 10;
        if pos + rdlen > dns.len() {
            return None;
        }
        if rtype == 1 && class == 1 && rdlen == 4 {
            addresses.push(Ipv4Addr::new(
                dns[pos],
                dns[pos + 1],
                dns[pos + 2],
                dns[pos + 3],
            ));
        }
        pos += rdlen;
    }
    Some(DnsReply {
        txid,
        rcode,
        addresses,
    })
}

/// Skip a (possibly compressed) DNS name, returning the position after it.
fn skip_name(dns: &[u8], mut pos: usize) -> Option<usize> {
    loop {
        let len = *dns.get(pos)?;
        if len == 0 {
            return Some(pos + 1);
        }
        if len & 0xc0 == 0xc0 {
            return if pos + 2 <= dns.len() { Some(pos + 2) } else { None };
        }
        if len & 0xc0 != 0 {
            return None;
        }
        pos += 1 + len as usize;
        if pos > dns.len() {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_checksums_dns_query() {
        let query = build_dns_query(0x504c, "cloudflare.com").unwrap();
        assert_eq!(&query[0..2], &[0x50, 0x4c]);
        assert_eq!(&query[2..4], &[0x01, 0x00]);
        assert_eq!(&query[4..6], &[0x00, 0x01]);
        // QNAME starts at offset 12: \x0acloudflare\x03com\x00
        assert_eq!(query[12], 10);
        assert_eq!(&query[13..23], b"cloudflare");
        assert_eq!(query[23], 3);
        assert_eq!(&query[24..27], b"com");
        assert_eq!(query[27], 0);
        assert_eq!(&query[28..32], &[0x00, 0x01, 0x00, 0x01]);

        assert!(build_dns_query(1, "").is_err());
        assert!(build_dns_query(1, "bad..domain").is_err());
    }

    #[test]
    fn checksum_is_valid() {
        // RFC 1071 example: header words 4500 0073 0000 4000 4011 0000 c0a8 0001 c0a8 00c7.
        let header: [u8; 20] = [
            0x45, 0x00, 0x00, 0x73, 0x00, 0x00, 0x40, 0x00, 0x40, 0x11, 0x00, 0x00, 0xc0, 0xa8,
            0x00, 0x01, 0xc0, 0xa8, 0x00, 0xc7,
        ];
        assert_eq!(checksum(&header), 0xb861);
    }

    fn sample_dns_response(txid: u16) -> Vec<u8> {
        let mut dns = Vec::new();
        dns.extend_from_slice(&txid.to_be_bytes());
        dns.extend_from_slice(&0x8180u16.to_be_bytes()); // QR=1, RD=1, RA=1, RCODE=0
        dns.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT
        dns.extend_from_slice(&1u16.to_be_bytes()); // ANCOUNT
        dns.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT
        dns.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT
        dns.extend_from_slice(&[7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0]);
        dns.extend_from_slice(&1u16.to_be_bytes()); // QTYPE A
        dns.extend_from_slice(&1u16.to_be_bytes()); // QCLASS IN
        dns.extend_from_slice(&[0xc0, 0x0c]); // pointer to name at offset 12
        dns.extend_from_slice(&1u16.to_be_bytes()); // TYPE A
        dns.extend_from_slice(&1u16.to_be_bytes()); // CLASS IN
        dns.extend_from_slice(&60u32.to_be_bytes()); // TTL
        dns.extend_from_slice(&4u16.to_be_bytes()); // RDLENGTH
        dns.extend_from_slice(&[93, 184, 216, 34]);
        dns
    }

    #[test]
    fn parses_dns_reply_through_ip_packet() {
        let dns = Ipv4Addr::new(1, 1, 1, 1);
        let client = Ipv4Addr::new(172, 16, 0, 2);
        let dns_payload = sample_dns_response(0x504c);
        let packet = build_udp_ipv4_packet(dns, client, 53, 53987, &dns_payload);
        let reply = parse_dns_reply(&packet, 53987, dns).expect("valid DNS reply");
        assert_eq!(reply.txid, 0x504c);
        assert_eq!(reply.rcode, 0);
        assert_eq!(reply.addresses, vec![Ipv4Addr::new(93, 184, 216, 34)]);

        // Wrong client port / server / truncated packets are ignored.
        assert!(parse_dns_reply(&packet, 1234, dns).is_none());
        assert!(parse_dns_reply(&packet, 53987, Ipv4Addr::new(8, 8, 8, 8)).is_none());
        assert!(parse_dns_reply(&packet[..30], 53987, dns).is_none());
        assert!(parse_dns_reply(&[], 53987, dns).is_none());
    }
}
