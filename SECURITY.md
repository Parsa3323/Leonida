# Security policy

## Supported versions

Only the newest release of Leonida and Leonida Panel gets security fixes. Update before you report a problem, as it may be fixed already.

## Report a problem

**Please don't describe a security problem in a public issue.** Use [Report a vulnerability](https://github.com/Parsa3323/Leonida/security/advisories/new) instead, which only the maintainer can read. If that page isn't available, open an [issue](https://github.com/Parsa3323/Leonida/issues) that only asks for a private way to get in touch, without any details.

It helps to say:

- What someone could do with it
- The steps to make it happen
- Leonida's version, and your system or phone
- For Leonida Panel, how it's installed

Leave out real server addresses, subscription links, passwords and keys, also from logs and screenshots.

## What happens next

Leonida is made by one person, so an answer can take a few days. You'll hear whether the problem is confirmed, and when a fix is out. Please keep it private until then. You'll be credited in the release if you'd like.

## How Leonida keeps traffic in

With all apps tunneled:

- **Names** are looked up inside the tunnel. On Windows other name servers are blocked meanwhile, and on a Mac and Linux the system is pointed at one inside the tunnel, then put back
- **IPv6** goes into the tunnel or nowhere, also when the server only has IPv4
- **After a crash**, the tunnel ends with Leonida or is ended on the next start, and the system proxy and name servers go back to what they were

- **Leonida's own ports** on a phone have a password that's new each time, so other apps can't come in and find out your server's address. A computer has open ones for apps you point at them

What it doesn't do:

- **Hide that a VPN is on.** Android tells every app that asks, also about apps you keep outside, and a website can guess it from your server's address
- In browsers only mode, just what follows the system proxy is covered. Other apps, and calls in a browser (WebRTC), can go around it
- The kill switch below is off until you turn it on, and without it, traffic goes out normally when a connection drops
- Profiles that choose their own routes decide themselves what goes through

### The kill switch

"Block connections without the VPN", in Settings under Tunnel, needs all apps in the tunnel. From connecting until you disconnect, nothing gets out around the VPN: not while it connects, drops or changes servers, and not when a connection fails.

- **Windows** uses the Windows Filtering Platform, **Linux** nftables and **a Mac** its packet filter, set up by Leonida's admin helper. The rules belong to the system, so they stay when Leonida or its helper crashes. Open Leonida again and press Unblock, or restart the computer: the rules never outlast a restart
- **What still gets out:** the VPN's own programs, the server's address, getting an address from the router (DHCP), and your local network when "Local network skips the tunnel" is on, though not name lookups there. Sites you chose to skip the tunnel still do
- **Android** does it with its own VPN, see the README
- **What it can't cover:** the time before Leonida connects after the computer starts, a virtual machine with a network adapter of its own, and other programs with admin rights, which can change the same rules

### Leonida's admin helper

On computers, a second copy of Leonida runs as admin to make the tunnel and the kill switch. It takes orders over a local connection from the Leonida that started it, which it proves with a 256-bit token from the system's secure random numbers, new each time.

### Files with a password

A `.leonida` file is encrypted with XChaCha20-Poly1305, and its key comes from your password with Argon2id. Leonida keeps neither. The [format](docs/leonida-file.md) is written down.

A [test](.github/workflows/leaks.yml) opens a real tunnel on Linux and a Mac and watches the network for lookups that get out. On all three systems, it turns the kill switch on and checks that nothing gets out without the tunnel. Nobody outside the project has audited Leonida yet.

## What counts

- Traffic or name lookups that leave the VPN when Leonida says they're covered, or that get past the kill switch
- Opening a `.leonida` file without its password, or a changed one that still opens
- Logins, keys or servers that other apps or people can read
- Running code or gaining admin rights through Leonida, a server link, a subscription or an update
- Getting into Leonida Panel, or another account on it, without its password

Problems in [xray-core](https://github.com/XTLS/Xray-core/security), [OpenVPN](https://github.com/OpenVPN/openvpn/security) or a VPN server itself belong with their own makers. If Leonida ships an affected version of one, please do report that here.

Only test on your own devices, servers and panels.
