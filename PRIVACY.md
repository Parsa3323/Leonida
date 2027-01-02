# Privacy policy

Leonida is a VPN app for Windows, macOS, Linux and Android. It has no servers of its own: it connects to the servers you add. Its makers don't see or sell anything about you. The one thing that's sent to them doesn't say who you are: [Help train AI](#help-train-ai).

## What stays on your device

- Your servers, subscriptions and settings.
- Your logins. On a computer they're in the system's own password store. On Android they're in Leonida's private storage, which other apps can't read, and Leonida leaves itself out of Android's backups.
- Logs of the connection, to find out what went wrong. Depending on the log level you choose, they can name sites you visited. They're never sent anywhere.
- What Leo-v1.5, Leonida's own small model, goes by to sort your servers and to notice when one acts differently: tests, connections, drops and speeds. It's deleted when you turn off both Advanced server sorting and Advanced security.

Uninstalling the Android app deletes all of it.

## Help train AI

This is a part of Advanced server sorting and has **no switch of its own**. Advanced server sorting turns on by itself once Leo-v1.5 is downloaded, and turning it off in Settings, under Leo, stops this too. If you turned Help train AI off while it had a switch, it stays off until you reset the settings. While it's on, once a day and while the VPN is connected, Leonida sends what helps Leo-v1.5 put better servers first:

- For up to 60 of your servers, without saying which they are: the protocol, such as VLESS or WireGuard, the place Leo-v1.5 gave it, and from the last two days when it was tested or used, its ping, whether pages came through, whether it dropped and how fast it was
- For the servers you used: where they were in the list, for how many minutes, roughly how much data went through in total, and whether you turned it off, switched to another or it dropped
- The hour of the day, whether it's a weekend, and whether it's a phone or a computer

**What is never in it:** your name, email or IP address, an ID for you or your device, the names, addresses or keys of your servers, and the sites or apps you use.

It goes to a collector that Leonida's maker runs on Cloudflare, whose [code is public](collector/worker.js). It goes through your VPN, so Cloudflare sees your server's address and not yours, and the collector doesn't save that either. It saves the day it came and what's listed above. Cloudflare handles the request under [its own privacy policy](https://www.cloudflare.com/privacypolicy/).

It's used only to train and test Leo-v1.5, isn't sold or shared, and is deleted from the collector after 90 days. As nothing says whose it is, what was already sent can't be found again to delete it sooner. Turning Advanced server sorting off deletes what's waiting on your device about the servers you used.

## Who Leonida talks to

- **Your VPN servers.** Your traffic goes through the server you pick. Whoever runs it can see where it goes, as with any VPN, so use servers you trust. Their own privacy policies apply.
- **Your subscriptions.** Leonida fetches them from the addresses you added, which see your IP address. A panel that limits how many devices use a subscription also gets a made-up ID for this device, and only when it asks for one. It says nothing about the device, and every panel gets a different one.
- **A Leonida Panel, if you sign in to one.** It gets your username and password when you sign in, and how much data you used on each of its servers. Whoever runs that panel runs it on their own, and its owner can see this.
- **The name servers in Settings.** They look up the sites you visit through the tunnel. At first they're Cloudflare's and Google's, and you can change them.
- **Cloudflare or Google, right after connecting.** Leonida loads one empty page through the server, to see if it works. Check the server in Settings turns this off. Testing the servers with Advanced server sorting on loads the same page through each of them.
- **A few public pages, for Advanced security.** After connecting, Leonida opens them through the server to see whether it changes them. Turning it off in Settings stops this.
- **GitHub, for updates and Leo-v1.5.** Leonida asks GitHub for the newest version and downloads both from there. On Windows, OpenVPN can also come from Chocolatey's site.
- **The collector for Leo-v1.5**, for [Help train AI](#help-train-ai), while Advanced server sorting is on.
- **Your own devices.** Paired devices find each other on the same network.

There are no ads, and nothing follows what you do or where you go.

## What the Android app may use

- **VPN:** to send your phone's traffic through the server you pick. Leonida doesn't look at it, keep it or change it for any other purpose.
- **NFC:** for LeoShare. What you share is only offered while its panel is open, goes encrypted to the phone held against yours, and never over the internet. While Leonida is on the screen, it also looks for a phone that shares something.
- **Camera:** only while you scan a QR code. The picture is read on the phone and isn't saved or sent.
- **Notifications:** to show the connection, and to tell you when it ends.
- **Installing apps:** only for Leonida's own updates, after you tap Install.
- **The list of apps:** to let you pick which ones use the VPN. It stays on the phone.

## This website

The site is hosted on GitHub Pages, which logs visitors' IP addresses for security. The site itself has no analytics and no cookies.

## Changes and questions

Changes to this policy are listed in Leonida's repository. Ask anything at https://github.com/Parsa3323/Leonida/issues.
