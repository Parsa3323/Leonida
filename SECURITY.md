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

What it doesn't do:

- In browsers only mode, just what follows the system proxy is covered. Other apps, and calls in a browser (WebRTC), can go around it
- Computers have no kill switch yet: when a connection drops, traffic goes out normally until you connect again. On Android, "Block connections without the VPN" covers this
- Profiles that choose their own routes decide themselves what goes through

A [test](.github/workflows/leaks.yml) opens a real tunnel on Linux and a Mac and watches the network for lookups that get out. Nobody outside the project has audited Leonida yet.

## What counts

- Traffic or name lookups that leave the VPN when Leonida says they're covered
- Logins, keys or servers that other apps or people can read
- Running code or gaining admin rights through Leonida, a server link, a subscription or an update
- Getting into Leonida Panel, or another account on it, without its password

Problems in [xray-core](https://github.com/XTLS/Xray-core/security), [OpenVPN](https://github.com/OpenVPN/openvpn/security) or a VPN server itself belong with their own makers. If Leonida ships an affected version of one, please do report that here.

Only test on your own devices, servers and panels.
