//! Asks the home router (UPnP) to let the game's port in, and to close it again afterwards.
//! Only helps some routers; without it the two sides still try to open the way themselves.
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(2);

pub struct Opening {
    control: SocketAddrV4,
    path: String,
    service: String,
    pub port: u16,
}

fn local(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local() || ip.is_loopback()
}

fn http(to: SocketAddrV4, request: &str) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&to.into(), WAIT).ok()?;
    s.set_read_timeout(Some(WAIT)).ok()?;
    s.write_all(request.as_bytes()).ok()?;
    let mut b = Vec::new();
    let _ = s.take(200_000).read_to_end(&mut b);
    Some(String::from_utf8_lossy(&b).into_owned())
}

fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let i = s.find(a)? + a.len();
    Some(s[i..].split_once(b)?.0.trim())
}

/// `http://1.2.3.4:80/path`
fn url(u: &str) -> Option<(SocketAddrV4, String)> {
    let (host, path) = u.strip_prefix("http://")?.split_once('/').unwrap_or((u.strip_prefix("http://")?, ""));
    let host = if host.contains(':') { host.to_string() } else { format!("{host}:80") };
    Some((host.parse().ok()?, format!("/{path}")))
}

fn service(xml: &str) -> Option<(String, String)> {
    xml.split("<service>").skip(1).find_map(|s| {
        let kind = between(s, "<serviceType>", "</serviceType>")?;
        let ours = kind.starts_with("urn:schemas-upnp-org:service:WANIPConnection:") || kind.starts_with("urn:schemas-upnp-org:service:WANPPPConnection:");
        ours.then_some((kind.to_string(), between(s, "<controlURL>", "</controlURL>")?.to_string()))
    })
}

impl Opening {
    fn call(&self, action: &str, body: &str) -> bool {
        let xml = format!(
            "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{0}\"><NewRemoteHost></NewRemoteHost><NewExternalPort>{1}</NewExternalPort><NewProtocol>UDP</NewProtocol>{body}</u:{action}></s:Body></s:Envelope>",
            self.service, self.port
        );
        let ask = format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPAction: \"{}#{action}\"\r\nContent-Length: {}\r\n\r\n{xml}",
            self.path, self.control, self.service, xml.len()
        );
        http(self.control, &ask).is_some_and(|r| r.split("\r\n").next().is_some_and(|l| l.contains(" 200")))
    }

    /// Blocks for a few seconds; run it on its own thread.
    pub fn new(port: u16) -> Option<Self> {
        let s = UdpSocket::bind("0.0.0.0:0").ok()?;
        s.set_read_timeout(Some(Duration::from_millis(300))).ok()?;
        let ask = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n";
        let start = Instant::now();
        let mut b = [0; 2048];
        while start.elapsed() < Duration::from_secs(3) {
            let _ = s.send_to(ask.as_bytes(), "239.255.255.250:1900");
            let Ok((n, std::net::SocketAddr::V4(from))) = s.recv_from(&mut b) else { continue };
            let text = String::from_utf8_lossy(&b[..n]);
            let Some((at, path)) = text.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("location")).and_then(|(_, v)| url(v.trim()))) else { continue };
            // Only ever talk to the box that answered, inside the home network.
            if at.ip() != from.ip() || !local(*at.ip()) {
                continue;
            }
            let Some(xml) = http(at, &format!("GET {path} HTTP/1.1\r\nHost: {at}\r\nConnection: close\r\n\r\n")) else { continue };
            let Some((service, control)) = service(&xml) else { continue };
            let (control, path) = url(&control).filter(|c| c.0.ip() == at.ip()).unwrap_or((at, format!("/{}", control.trim_start_matches('/'))));
            let probe = UdpSocket::bind("0.0.0.0:0").ok()?;
            probe.connect(at).ok()?;
            let me = probe.local_addr().ok()?.ip();
            let o = Opening { control, path, service, port };
            // An hour's lease, so that a crash does not leave the port open; some routers only know "for ever".
            for lease in [3600, 0] {
                let body = format!("<NewInternalPort>{port}</NewInternalPort><NewInternalClient>{me}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>Trickshot</NewPortMappingDescription><NewLeaseDuration>{lease}</NewLeaseDuration>");
                if o.call("AddPortMapping", &body) {
                    return Some(o);
                }
            }
            return None;
        }
        None
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        self.call("DeletePortMapping", "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_a_router_description() {
        let xml = "<root><service><serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType><controlURL>/l3</controlURL></service><service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/ctl/IPConn</controlURL></service></root>";
        assert_eq!(service(xml).unwrap().1, "/ctl/IPConn");
        assert_eq!(url("http://192.168.1.1:5000/rootDesc.xml"), Some(("192.168.1.1:5000".parse().unwrap(), "/rootDesc.xml".into())));
        assert_eq!(url("http://192.168.1.1"), Some(("192.168.1.1:80".parse().unwrap(), "/".into())));
        assert_eq!(url("https://a"), None);
    }
}
