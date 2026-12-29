//! What phones need of Windows: a way through its firewall, and which of the
//! addresses of this computer they can reach.

use std::net::Ipv4Addr;
use std::path::Path;
use windows::core::{Interface, Result, BSTR, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_BUFFER_OVERFLOW};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::WindowsFirewall::*;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::IEnumVARIANT;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

/// How the rule is called in the list of Windows.
const RULE: &str = "Skylight: files from phones on this network";
const TCP: i32 = 6;
const ANY: i32 = 256;

/// Runs this with COM, on a thread of its own kind.
fn with_com<T>(run: impl FnOnce() -> T) -> T {
    let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let done = run();
    if ready {
        unsafe { CoUninitialize() };
    }
    done
}

/// A rule of the firewall for what comes in, as far as it matters here.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rule {
    allows: bool,
    protocol: i32,
    profiles: i32,
}

/// Whether phones get through. One rule that blocks counts more than any that allow.
fn open(rules: &[Rule], profiles: i32) -> bool {
    let ours = |r: &&Rule| matches!(r.protocol, TCP | ANY) && r.profiles & profiles != 0;
    let mut own = rules.iter().filter(ours).peekable();
    own.peek().is_some() && own.all(|r| r.allows)
}

/// Whether the firewall lets phones reach this program. Has to be known before
/// it listens: for a user who is no administrator, Windows then adds rules that
/// block it, whatever is answered.
pub fn allowed() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    // Should the firewall not say, someone else may look after it.
    with_com(|| unsafe { look(&exe) }).unwrap_or(true)
}

unsafe fn look(exe: &Path) -> Result<bool> {
    unsafe {
        let policy: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?;
        let now = policy.CurrentProfileTypes()?;
        let on = [NET_FW_PROFILE2_DOMAIN, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC].into_iter()
            .filter(|p| now & p.0 != 0)
            .filter(|p| policy.get_FirewallEnabled(*p).is_ok_and(|on| on.as_bool()))
            .fold(0, |all, p| all | p.0);
        if on == 0 {
            return Ok(true);
        }
        let (own, mut rules) = (exe.to_string_lossy().to_lowercase(), vec![]);
        let list: IEnumVARIANT = policy.Rules()?._NewEnum()?.cast()?;
        loop {
            let (mut one, mut got) = ([VARIANT::default()], 0);
            if list.Next(&mut one, &mut got).is_err() || got == 0 {
                break;
            }
            let Ok(rule) = IDispatch::try_from(&one[0]).and_then(|r| r.cast::<INetFwRule>()) else { continue };
            // Many are for no program, and few for this one.
            if !rule.ApplicationName().is_ok_and(|n: BSTR| String::from_utf16_lossy(&n).to_lowercase() == own) {
                continue;
            }
            if rule.Direction()? == NET_FW_RULE_DIR_IN && rule.Enabled()?.as_bool() {
                rules.push(Rule { allows: rule.Action()? == NET_FW_ACTION_ALLOW, protocol: rule.Protocol()?, profiles: rule.Profiles()? });
            }
        }
        // More than one kind of network may be there at once.
        Ok([1, 2, 4].into_iter().filter(|p| on & p != 0).all(|p| open(&rules, p)))
    }
}

/// Text that PowerShell takes as it is. It also ends one at the curly quotes.
fn quoted(text: &str) -> String {
    let twice = |c: char| if "'\u{2018}\u{2019}\u{201a}\u{201b}".contains(c) { vec![c, c] } else { vec![c] };
    format!("'{}'", text.chars().flat_map(twice).collect::<String>())
}

/// Takes away what blocks this program, and lets in what is on the same network.
/// Public networks too, as Windows often takes the one at home for one.
fn script(exe: &str) -> String {
    let (exe, name) = (quoted(exe), quoted(RULE));
    format!(
        "$ErrorActionPreference = 'Stop'; \
         Get-NetFirewallApplicationFilter -Program {exe} -ErrorAction SilentlyContinue | Get-NetFirewallRule | \
         Where-Object {{ $_.Direction -eq 'Inbound' -and ($_.Action -eq 'Block' -or $_.DisplayName -eq {name}) }} | Remove-NetFirewallRule; \
         New-NetFirewallRule -DisplayName {name} -Direction Inbound -Action Allow -Program {exe} \
         -Protocol TCP -RemoteAddress LocalSubnet -Profile Any | Out-Null"
    )
}

/// Asks the user, through Windows, to let phones in. Waits for the answer.
pub fn allow() {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut folder = [0; 260];
    let long = unsafe { GetSystemDirectoryW(Some(&mut folder)) } as usize;
    let Some(folder) = folder.get(..long).filter(|f| !f.is_empty()) else { return };
    // By its whole path, so that no other program of that name is run.
    let shell = HSTRING::from(format!("{}\\WindowsPowerShell\\v1.0\\powershell.exe", String::from_utf16_lossy(folder)));
    let what = HSTRING::from(format!("-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command \"{}\"", script(&exe.to_string_lossy())));
    let verb = HSTRING::from("runas");
    with_com(|| unsafe {
        let mut ask = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(shell.as_ptr()),
            lpParameters: PCWSTR(what.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        // Whether it worked is looked up afterwards.
        if ShellExecuteExW(&mut ask).is_ok() && !ask.hProcess.is_invalid() {
            WaitForSingleObject(ask.hProcess, INFINITE);
            let mut code = 0;
            let _ = GetExitCodeProcess(ask.hProcess, &mut code);
            let _ = CloseHandle(ask.hProcess);
        }
    });
}

/// A connection of this computer.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Link {
    ip: Ipv4Addr,
    /// It leads somewhere, unlike those of virtual machines.
    leads: bool,
    /// Lower ones are used first.
    metric: u32,
}

/// Those that a phone could be on too, the likeliest first.
fn sorted(mut links: Vec<Link>) -> Vec<Ipv4Addr> {
    links.retain(|l| !l.ip.is_loopback() && !l.ip.is_link_local() && !l.ip.is_unspecified());
    links.sort_by_key(|l| (!l.leads, !l.ip.is_private(), l.metric));
    links.into_iter().map(|l| l.ip).collect()
}

pub fn addresses() -> Vec<Ipv4Addr> {
    let how = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    // It may grow between two calls.
    for _ in 0..4 {
        // Of eight bytes each, as what is in it has to start at such places.
        let mut room = vec![0u64; size as usize / 8 + 1];
        let first = room.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        let done = unsafe { GetAdaptersAddresses(AF_INET.0.into(), how, None, Some(first), &mut size) };
        if done == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        return if done == 0 { sorted(unsafe { links(first) }) } else { vec![] };
    }
    vec![]
}

unsafe fn links(mut next: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<Link> {
    let mut all = vec![];
    unsafe {
        while let Some(one) = next.as_ref() {
            next = one.Next;
            // Neither a tunnel nor this computer itself.
            if one.OperStatus != IfOperStatusUp || !matches!(one.IfType, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211) {
                continue;
            }
            let mut address = one.FirstUnicastAddress.cast_const();
            while let Some(a) = address.as_ref() {
                address = a.Next;
                let Some(at) = a.Address.lpSockaddr.cast::<SOCKADDR_IN>().as_ref() else { continue };
                if at.sin_family == AF_INET {
                    let ip = Ipv4Addr::from(u32::from_be(at.sin_addr.S_un.S_addr));
                    all.push(Link { ip, leads: !one.FirstGatewayAddress.is_null(), metric: one.Ipv4Metric });
                }
            }
        }
    }
    all
}

/// Bytes that the user can still write there.
pub fn free(folder: &Path) -> Option<u64> {
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// Says of a file that it came from elsewhere, so that Windows warns before it
/// runs a program.
pub fn mark(path: &Path) {
    let mut to = path.as_os_str().to_owned();
    to.push(":Zone.Identifier");
    // Not every disk can keep that.
    let _ = std::fs::write(to, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_that_blocks_counts_most() {
        let rule = |allows, protocol, profiles| Rule { allows, protocol, profiles };
        let all = NET_FW_PROFILE2_ALL.0;
        assert!(!open(&[], 4));
        assert!(open(&[rule(true, TCP, all)], 4) && open(&[rule(true, ANY, 4)], 4));
        assert!(!open(&[rule(true, TCP, all), rule(false, TCP, 4)], 4));
        // Neither for other networks, nor for other kinds of traffic.
        assert!(!open(&[rule(true, TCP, 2)], 4) && !open(&[rule(true, 17, all)], 4));
        assert!(open(&[rule(true, TCP, all), rule(false, 17, all), rule(false, TCP, 2)], 4));
    }

    #[test]
    fn a_path_cannot_end_the_text_it_is_in() {
        assert_eq!(quoted("C:\\it's"), "'C:\\it''s'");
        assert_eq!(quoted("a\u{2019}; b"), "'a\u{2019}\u{2019}; b'");
        // It stands between these on the command line.
        assert!(!script("C:\\a b\\skylight.exe").contains('"'));
    }

    #[test]
    fn the_network_of_the_phone_comes_first() {
        let link = |ip: [u8; 4], leads, metric| Link { ip: ip.into(), leads, metric };
        let all = vec![
            link([192, 168, 99, 1], false, 5), link([127, 0, 0, 1], true, 1), link([169, 254, 3, 4], true, 1),
            link([203, 0, 113, 9], true, 5), link([192, 168, 1, 20], true, 50), link([10, 0, 0, 7], true, 25),
        ];
        let want: [Ipv4Addr; 4] = [[10, 0, 0, 7].into(), [192, 168, 1, 20].into(), [203, 0, 113, 9].into(), [192, 168, 99, 1].into()];
        assert_eq!(sorted(all), want);
    }

    #[test]
    fn this_computer_can_be_asked() {
        assert!(free(&std::env::temp_dir()).is_some_and(|f| f > 0));
        assert!(addresses().iter().all(|a| !a.is_loopback()));
        assert!(with_com(|| unsafe { look(Path::new("C:\\no such program.exe")) }).is_ok());
    }
}
