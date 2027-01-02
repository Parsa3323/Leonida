# Changelog

Only the main changes of each version. Smaller fixes are left out.

## Unreleased

- Servers from Marzban, 3x-ui, PasarGuard, Remnawave and other panels work with everything their panel sets: mux, fragments, noise, XHTTP's extra settings, ECH, moving between ports, and going through a second server. Leonida also takes subscriptions that are whole Xray configs, and one that picks between servers becomes a smart server.
- A subscription shows its panel's message, with links to get help and to the account's page (on phones they're in its menu), and is refreshed as often as the panel asks. Panels that limit how many devices use a subscription work too.
- Send noise first, in Settings under V2Ray, for servers that go over UDP. Share one connection now lets you choose what happens to QUIC.
- On phones, choosing apps for the tunnel has a new page with all of them, the chosen ones on top.
- LeoShare, on phones with NFC: hold a server, tap Share, then LeoShare, and hold the backs of two phones together. It goes over encrypted, straight from one phone to the other.
- The Devices page shows your devices on one line, with which ones are nearby and what they're connected to. The ? on it shows in 3D how pairing works.
- Devices on the same network find each other reliably. Android 17 blocks that until you allow it, and Leonida now asks when you pair a device or share the connection.
- Settings has a Leo page with everything Leo-v1.5 does: Advanced server sorting, Smart network mixing and Advanced security.
- Help train AI is always on now and no longer has a switch, also if you had turned it off. What it sends is the same: how your servers did, without names, addresses, sites or anything about you.
- You can scroll the list on phones while it refreshes, all the way to its end.
- On phones, a subscription shows when Leo-v1.5 is checking or sorting its servers, and exporting asks for the password on its own step, so it fits above the keyboard.
- On Windows, Leonida also updates itself when it started with the computer and nothing was opened since.
- Other apps on a phone can no longer reach Leonida's own ports and find out your server's address through them.
- V2Ray and WireGuard connect as soon as they're ready, over half a second sooner.
- Your server stays selected when your provider changes its link.
- Phones do much less work for the same traffic while connected with V2Ray or WireGuard, and the connection page uses less battery.
- Refreshing is done as soon as the pings are in. Advanced server sorting loads its pages through the servers after that, and sorts again when it knows more.
- Early releases, a switch in Settings under General, gives you new versions before everyone else. It's off until you turn it on.
- Warnings show under the connection's state instead of under the slider, and are shorter.

## 0.9.2

- Leo-v1.5 replaces Leo-v1. It downloads by itself, and Leo-v1 works until it's here.
- Advanced server sorting puts servers that let nothing through last. After the pings it loads a tiny page through each server, as many answer a ping and don't work.
- Change apps without reconnecting keeps the connection to the server on phones too. On a computer, going from browsers to apps no longer reconnects either. It only asks for admin permission.
- Help train AI, a switch in Settings under General that's on until you turn it off. Once a day it sends how your servers did and which ones you picked, without names, addresses, sites or anything about you. The new privacy policy lists all of it.
- The Connection page on phones takes less battery, and the notification updates less often while nothing moves.

## 0.9.1

**Critical update.** It makes the update button on phones work again, and makes Leonida on computers safer.

- A kill switch on computers: Block connections without the VPN, in Settings under Tunnel. From connecting until you disconnect, nothing gets out around the VPN, even while it drops, changes servers or Leonida crashes. It works on Windows, Linux and Mac when all apps go through the tunnel, and is off until you turn it on.
- Files with a password: Export, in the menu of a server or subscription, saves the servers you choose to one .leonida file that only opens with your password. Add it as a file on any device with Leonida. It works for V2Ray, WireGuard, OpenVPN, SSH and proxy chains.
- Leonida's admin helper on computers proves itself with a token from the system's secure random numbers.

## 0.9.0

- Check the server, in General, works with OpenVPN too.
- Advanced security, in General: after connecting, Leonida tests the server and gives it a score out of 10, with the reasons. It looks for missing encryption, fake certificates, changed pages, leaks of your IP address and site names, and a server that isn't in the country it says. Leo-v1 helps with one part: noticing when a server acts differently than before. You pick when it warns: Low only does for fake certificates or changed pages, Medium at 6 out of 10 or less, and Max does for any problem. It's on Low, can be turned off, and needs Leo-v1 to be downloaded.
- IP ranges, in Tunnel: use the VPN only for the addresses you write down, or for all but those.
- Advanced server sorting, in General: Leonida's own model, Leo-v1, puts the servers that work best for you first, from their tests, connections, drops and speeds. Leo-v1 downloads by itself, 1 MB or less, but not on mobile data or a VPN. The option goes on once it's here, and you can turn it off. Leo-v1 updates along with Leonida, and the old one works until the new one is ready. What it learns from never leaves the device.
- SSH servers: any server you can sign in to with SSH works as a VPN, with a password or a private key. Leonida remembers the server's own key and won't connect if it changes.
- Proxy Chain: connect through up to five of your servers, one after another. Only the first sees your device, and sites only see the last.
- Use two networks together: Wi-Fi and mobile data on the phone, and Wi-Fi, a cable or a phone over USB on a computer. So what opens several connections gets the speed of both. Smart network mixing, right below it, has Leo-v1 pick the network where each connection should finish first. Using two networks is off until you turn it on.
- Critical updates for Leonida Panel. Its settings choose what happens when one comes out: it installs automatically, it warns, or it's ignored. A switch downloads them automatically, so they're ready to install.
- People in the panel have a role, User or Admin. When a critical update comes out and the panel is set to warn, admins are asked in their Leonida whether to install it, in a notification that stays until someone answers.
- When no admin can be reached, the panel asks its owner with a browser notification instead.
- On the phone, the update button works on the connection page again. In 0.8.1 and 0.8.2 it only did from Profiles or Settings.

## 0.8.2

- Critical updates: when a release is marked critical, every older Leonida from this version on downloads it right away, also while connected, and installs it by itself as soon as the VPN is off. A bar under the title shows how far it is.
- Critical updates have levels. One can also turn off connecting until it's installed, with the slider, the widgets and the tile greyed out, or keep all of Leonida offline except for the update itself.
- Small updates: from this version on, Leonida downloads only what changed, like 4 MB instead of 59 on Android and 1 MB instead of 20 on Windows. Nothing is compiled on the device, and if a small update doesn't work out, it downloads the whole one.
- Leoray: smart servers from a Leonida Panel are now called Leoray in Leonida. The panel can make one in a click, with Hysteria 2, VLESS and WireGuard servers behind it, and Leonida uses the first that works.
- When the server a Leoray picked stops answering, Leonida finds another one that works and moves to it by itself. On computers, this works when Leonida runs as the system proxy.
- Only in Leonida, a new switch for smart servers in the panel. On, their servers leave people's subscription links, and those the panel runs with Xray are disguised in a way only that panel has. Off, other apps can use them too.
- Connecting to a smart server with Hysteria 2 servers in it is about two seconds faster.
- On the phone, every connection carries on right after the phone changes between Wi-Fi and mobile data. When nothing comes back, Leonida reaches the server again by itself.
- OpenVPN profiles with several servers connect to the one that answers first, and move on from one that's down sooner.
- WireGuard stays connected while idle, and phones use smaller packets, so pages don't stall on mobile networks.
- On the phone, the connection page is drawn with much less work, so slower phones lag less and the battery lasts longer.
- OpenVPN profiles show their own name or their file's name, and the server's address only when they have neither.
- The phone app opens without the animation from 0.8.0.

## 0.8.1

- OpenVPN connects faster. On phones and Macs it asks the server for its settings sooner and more often, and on Windows it no longer waits a fixed time for the network adapter.
- The phone app opens faster. Opening it again while connected no longer waits three seconds on the logo.
- On the phone, Leonida no longer opens to an empty screen when Android restarts it, like right after an update.
- The phone's opening animation is much smoother, as it no longer waits for the page loading under it.
- On the phone, swiping quickly between pages no longer gets stuck or lands in the wrong place.
- On the phone, the connection page shows the earth instead of the helmet, with the server's country filled with its flag.
- The phone finds the country of servers whose names don't say one, like most OpenVPN files, and shows its flag. It looks that up on the phone itself.
- On the phone, a notification tells you when the VPN is on but nothing gets through.
- When a server asks for a password, the slider keeps loading until you sign in or cancel.
- On the phone, the lines around the earth start at the top, stay until the circle is full, then fade and shrink away one by one, and are still there when you open Leonida again.
- On the phone, power saving mode turns on Leonida's own battery saving too, also while charging, and the earth and the time turn yellow.
- On the phone, errors are shown under the connection's state and always fit.
- On the phone, the + in Profiles is a pill that opens a menu under it, and scanning a QR code no longer makes a sound.

## 0.8.0

![The phone app before and after 0.8.0](https://leonidaclient.cv/img/0.8.0-phone.png)

- A new look on the phone. The connection page shows the helmet in a ring of lines that lights up as you connect, then the time and the speed each way. Profiles and Settings are made of cards, and a subscription's options are behind ⋮.
- On the phone, the + in Profiles opens into its menu, and holding a server or subscription blurs the page behind it.
- The home screen widgets have the same look, and there's a new square one between the small and the wide one.
- The first time Leonida opens on the phone, a heavy T falls into the helmet.
- On the phone, the field you type in stays above the keyboard.
- On the phone, Leonida uses much less battery while connected: its notifications update less often, half as often in low power mode, and rest while the screen is off.
- On the phone, apps no longer get stuck on servers without IPv6: with V2Ray and WireGuard servers they use IPv4 right away.
- On the phone, errors only show. The error haptic is only for a connection that fails while you're on the connection page.
- On the phone, swiping to another page moves the bar at the bottom once you let go.

## 0.7.7

- On the phone, Leonida can be used by assistants: they can connect, disconnect, say whether it's on and pick a server by name or country, without opening Leonida. It needs Android 16 or newer and an assistant that Android allows to use apps. Gemini only does this for apps Google accepted from Google Play, which Leonida isn't on yet.
- On Samsung phones, routines can connect, disconnect or connect to a server.
- Fewer ways around the VPN: OpenVPN no longer lets IPv6 or name lookups out next to it, and on a Mac and Linux names are looked up inside the tunnel instead of at your router. After a crash, Leonida clears up a connection that was left running.
- Testing the servers now sorts them, with the fastest first, on computers and phones and in the servers widget. Sort by ping in Settings, General turns it off.
- On a computer, the tabs in Settings scroll sideways when the window is narrow, and opening the last one no longer pushes the whole window along.

## 0.7.6

- Smart servers in Leonida Panel: people see one server, and a flow you draw on the new Automation page decides which one they get. Join blocks for connecting, ifs, repeats, waits and messages, with pings measured on each person's own device. A panel that hosts servers can also make a new one by itself when people's apps can't reach the old one. Older versions of Leonida tell people to update.
- Packs in Leonida Panel: put servers and smart servers together on the new Packs page, then give people the pack instead of ticking each server. When you change a pack, everyone who has it gets the change.
- A user's subscription link from Leonida Panel opens a page in a browser, with their data and end date, a QR code for V2Ray apps, and their OpenVPN and WireGuard files to download. V2Ray apps read the same link as before.
- On the phone, a page no longer gets stuck halfway when a palm or another finger touches the screen during a swipe.

## 0.7.5

- On the phone, Block connections without the VPN in Settings, under Tunnel, keeps apps off the internet from connecting until you disconnect, whenever the VPN itself isn't up, like while it drops or changes servers. It works when all apps go through the tunnel.
- On the phone, a subscription's name and buttons in Profiles stay at the top while you scroll through its servers. They slide away as you scroll down, and come back as you scroll up.
- On the phone, swiping sideways on an empty part of a page moves between Connection, Profiles and Settings.
- On the phone, the servers widget updates without flickering, and shows a scroll bar while you scroll.
- On the phone, Leonida's servers and logins are left out of Android's backups, and the QR code reader no longer sends usage statistics to Google.

## 0.7.4

- On the phone, Save battery in Settings, under General, is on at first. When the battery is low, going by how long Android says it will last, Leonida uses less. When it's nearly empty, it disconnects, closes and tells you.
- On the phone, holding Leonida's icon lists your servers, and tapping one connects to it. With no servers yet, it offers ways to add one.
- On Android 16 and later, the notification becomes a live one while other devices use your connection, over the hotspot or through paired devices.
- On the phone, the button in the control center connects again, instead of staying at Connecting.
- On the phone, the profile list keeps scrolling when a pull to refresh turns into a scroll, and while it refreshes.
- On the phone, swiping the Settings tabs always scrolls them. To slide the highlight to another tab, hold it for a moment first.
- On the phone, picking a server in the servers widget also picks it in Leonida, and the other way around. While connected, the other servers in the widget are greyed out, as in Leonida.
- On the phone, .ovpn files can be opened with Leonida from the file manager.
- On the phone, the QR scanner reads dense and far away codes, light codes on a dark background like the panel's, and the panel's sign-in codes. It also works without Google Play.
- On the phone, the bars at the top and bottom stay dark when the phone is in light mode.
- On the phone, holding any server opens a menu with Connect, and the list holds still behind it.
- Share a server or subscription with a QR code or its link: hold it on the phone, or right-click it on a computer.
- The QR scanner can read a code from a picture in the gallery.
- Leonida tells you when it's connected but nothing gets through the server. Check the server in Settings turns this off.
- The servers widget has a button that tests the servers.
- On the phone, the list of apps to tunnel loads faster and is bigger, with larger icons.
- Change apps without reconnecting works with OpenVPN profiles too, on the phone and on Windows and Linux.
- On the phone, the connection's notification only says Connected and the server. Expanding it shows the time, the speed and Disconnect. Clear all leaves it there, and it comes right back if it's swiped away.

## 0.7.3

- On the phone, pulling the profile list down also looks for a new version of Leonida.
- A subscription that can't be refreshed says so under its own name, instead of looking like a failed connection. Opening Leonida without internet shows no error at all.
- Settings, under Tunnel, has Change apps without reconnecting, which is off at first. With it on, choosing which apps are tunneled applies right away while connected, and on a computer so does the system proxy.
- When connecting or disconnecting fails, the slider turns red as it slides back. On the phone, the screen shakes too, with a tick for every swing.

## 0.7.2

- On the phone, a servers widget lists your servers with the same flags as Leonida. Tap one to pick it, then its button connects to it.
- On the phone, widgets connect even when Leonida isn't running, and opening Leonida afterwards shows the connection with its server and protocol. Only a widget's circle and the space just around it connect, and tapping anywhere else opens Leonida.
- On the phone, tapping a widget many times in a row no longer leaves it stuck or disconnected, and widgets don't flicker while connected.
- The widgets look like Leonida, with its font, and the widget list shows a preview of each one.
- On the phone, switching pages or Settings tabs quickly no longer lags.
- In Settings, lists line up with the number boxes above and below them.

## 0.7.1

- On the phone, the home screen widgets and the quick settings tile connect right there, to the last server, without opening Leonida. The tile shows Connecting and Connected as it happens, and holding it opens Leonida.
- The wide widget shows how long you've been connected. Both widgets can be resized, and the wide one made taller shows the server, the time connected and the speed.
- On the phone, the QR code scanner has a frame to aim with and plays a sound and a tap when it finds a code. Back or Cancel stops it without showing an error.
- On the phone, holding a server or subscription opens a phone-style menu that lights up what it's for.
- On the phone, switches have their own feel, and phones without fine haptics get short vibrations instead.
- On the phone, a fast flick of the connect slider finishes the slide.
- On the phone, buttons are bigger, and the Settings tabs fade away while scrolling down.

## 0.7.0

- Leonida Panel asks what it's for at setup, and at the top of Settings: Host, Middleman or Both. The menu shows only the pages that choice uses.
- In Leonida Panel, each user shows a small ring of how much of their data limit is used, and the Xray and VPN pages start with the panel's own address, so they need no setup.
- If the computer shuts off while connected, Leonida gives the internet back on its next start, and its saved servers and settings survive the shutdown.
- Leonida Panel's Settings can send every server through the panel at once, with Everything through the panel.
- In Leonida Panel, any server can go through the panel, V2Ray, OpenVPN, WireGuard, a subscription link or another panel: people connect to the panel, and it passes their traffic on to the server. Leonida and subscription links get the panel's address, so their apps never reach the server's own.
- A device with a green dot at the top shows when Leonida connects through another device or shares its connection with one. Tapping it asks to disconnect, or to stop sharing.
- On the phone, the fade at the bottom goes away while the keyboard is up, so the field being typed in stays visible.
- Settings choose where a subscription's information entries, like what's left, go: under its name, in its list as servers, or hidden.
- On the phone, Add has QR code, which scans a subscription link or share links with the camera.
- On the phone, each subscription and Local has its own test button, in place of the Test button at the top.
- On the phone, Settings slides in like the other pages, and its tab highlight stays put while it opens.
- On the phone, two home screen widgets and a quick settings tile connect and disconnect Leonida, and show whether it's connected.
- The shortcuts from holding Leonida's icon each have their own icon.
- The update pill on the phone and in Leonida Panel grows or shrinks smoothly to its new words after each tap.

## 0.6.1

- On the phone, letting go of the connect slider past 65% finishes the slide, down from 70%.
- On the phone, the VPN keeps running after you swipe Leonida away from recent apps, and opening Leonida again shows it connected.
- Hold Leonida's icon on the phone for Connect, Disconnect and Test servers.
- Phone updates open in Android's normal install screen, so they install on the first tap, also after Play Protect asks.

## 0.6.0

- Pair your phones and computers with a six-digit code in Settings, under Devices. On the same network, a paired device that's connected shows in Profiles with its server, and Connect through it uses its VPN, encrypted with a key only the two share, even while your own VPN is on. Works with V2Ray, WireGuard and, on computers, OpenVPN. A Leonida Panel can turn sharing off in its Settings.
- Leonida Panel runs WireGuard and OpenVPN servers too, on its new WireGuard & OpenVPN page, next to xray. Everyone you give one gets a WireGuard key or an OpenVPN login of their own, filled in by Leonida, counted by the panel and cut off when their account stops. Set the network, name servers, split routes, ciphers, tls-crypt or tls-auth, TLS version, MTU, keepalive, mssfix, host settings and extra OpenVPN lines. The Docker image comes with the newest WireGuard and OpenVPN at each release, and they only run once docker-compose.yml lets the panel manage the network.
- On the phone, the update downloads in a notification of its own and carries on after Leonida closes. Tap the pill or the notification to pause it for as long as you like, also across restarts, and it goes on from where it stopped.
- Connecting stops an update that's downloading on a computer, so updates never go through a VPN unless its panel allows it, and it starts again once the VPN is off.
- Errors are one short line, like "Couldn't connect", and a failed update says nothing.
- The tray's right-click menu shows what you're connected to and can connect to your last server, test the servers, update subscriptions and open Settings.
- The Mac app has OpenVPN built in, the newest version with each release, so Homebrew isn't needed.
- On Linux, Leonida installs OpenVPN itself when it's missing, and the .rpm brings it along like the .deb.
- On the phone, letting go of the connect slider past 70% finishes the slide by itself.
- Pulling the server list down to refresh follows the finger smoothly and springs back.
- The phone's notifications show Leonida's helmet, and the connection's time sits in the text, apart from the server's name.

## 0.5.4

- Leonida Panel runs servers itself, like Marzban or Hiddify. Its new Xray page makes any inbound: VLESS, VMess, Trojan, Shadowsocks (2022 too) or Hysteria 2, over raw TCP, WebSocket, gRPC, HTTPUpgrade, XHTTP or mKCP, with TLS or Reality. Start from one of 13 presets or set each part yourself, change an inbound later, and add any other xray setting as JSON. The panel writes xray's config and keeps it running, and everyone you give one gets a key of their own, counted there and taken off when their account stops. The Docker image comes with xray.
- Host settings put another address, port, SNI or Host in an inbound's links, for a CDN in front, like Marzban's hosts.
- A Leonida Panel on each VPN server can be added to your main panel as a server, with an API key. Everyone you give it gets an account there made for them, kept on or off with theirs, and their data is added up on the main panel.
- A user's subscription link carries the servers from their accounts on other panels too, so other V2Ray apps get everything from one link.
- The Xray page shows xray's logs, with a filter.
- Core settings hold the rest of xray's config, like outbounds, routing and DNS, and xray checks them before they're saved.
- Leonida connects to Hysteria 2 and mKCP servers, and trusts a self-signed certificate by its fingerprint when a link has one. Links that asked to skip the certificate check no longer stop xray from starting.
- Each user has a subscription link for other V2Ray apps, like v2rayNG or Hiddify, in the share window. Apps show their data and end date from it, and **New link** replaces one that was shared too far.
- The panel has an API for scripts and bots. Make keys in Settings that can only read or also change users and servers. Each key may make 300 requests a minute, and none can change your password, the settings or other keys.
- The app waits for its font before it shows anything, so it no longer flashes in a plain one while it opens.
- Installing an update shows a turning ring from the click until Leonida restarts, and the phone's pill says Installing, so it's clear something is happening.

## 0.5.3

- Connecting without internet fails at once and says so, instead of waiting.
- On the phone, the connect slider stays where it belongs after switching pages while connecting.
- OpenVPN profiles connect on the phone too, through Android's VPN, with the same sign-in and key password prompts as on a computer.
- A computer finds a phone sharing Leonida on its hotspot even when it has other network adapters, like a cable or a VPN's.
- On the phone, swiping up or down on the Settings tabs scrolls the page, swiping sideways scrolls the tabs when they don't fit, and only a sideways drag from the open tab moves its highlight.
- On the phone, Profiles and Settings run on under the tab pill and fade out behind it.

## 0.5.2

- Phone updates install through Android's own installer: after one OK, Leonida closes, Android shows its Updating screen and opens the new version. If Android can't update it, a notification says why in plain words.
- The phone app can't be pinched or zoomed out anymore, and nothing pans sideways.
- A calmer phone layout: the connection sits in the middle of its page with the slider right under it, the tab pill drops its shadow, rows share one rhythm, and Profiles shows Account by name while signing in moves into Add.
- While the phone app starts, it shows the shape of the Connection page instead of a blank screen, and a subscription still loading shows placeholder rows instead of an empty list.
- Android opens on Leonida's helmet on the app's own dark, with no white square, and holds it until the app has drawn, so no blank web page shows. When no server is chosen, the details step back in gray.

## 0.5.1

- On the phone, slide a finger along the tab pill to move between pages, and each page slides in from the side of its tab. In Settings, the tab highlight slides between Tunnel, General and the rest, and can be dragged along them.

## 0.5.0

- Leonida for Android, in the same style, on three pages picked from a pill at the bottom: your connection with the slider under your thumb, your profiles, and the settings. V2Ray and WireGuard servers, subscriptions and panel accounts work through Android's own VPN, and the slider, taps and connecting can be felt. OpenVPN comes later.
- While connected on a phone, a live notification shows the speed each way and has a Disconnect button, and another tells you if the connection ends on its own.
- On the phone, choose which apps go through Leonida: all, only the ones you pick, or all but those.
- Share a phone's connection over its hotspot. A computer with Leonida finds the phone by itself and connects through it, and other devices use it as a proxy.
- Pull the profile list down on the phone to refresh subscriptions and test the servers.
- New versions show as a pill at the top right of the phone app, which downloads and installs only when you tap it.
- Errors say what happened in plain words, instead of xray's own messages.

## 0.4.0

- A panel server can be a subscription link, like the one Marzban makes for each user. Leonida fetches it and shows every server in it, and it's for one person by default.
- Leonida Panel can make accounts on Marzban, PasarGuard, Marzneshin, 3x-ui, x-ui, Hiddify and s-ui. Add one with **Add → Another panel**: everyone you give it gets their own account there through its API, turned on and off and ended with theirs, its data counted toward their limits, and its subscription handed to Leonida.
- An OpenVPN server on the panel can let each person type their own username and password. Choose **Each person types their own** under OpenVPN login in the server's window, and Leonida asks for it the first time they connect.
- Give a panel server an icon, one of 20 symbols or any country's flag, in its window. Leonida shows it beside the server instead of the flag its name suggests.
- A one-person OpenVPN server in a user's window has a settings button, or right-click, to set its OpenVPN login right there.
- Leonida Panel comes as a ready-made Docker image for x64 and ARM, with build numbers of its own shown at the foot of its sidebar, and updates itself when you ask: a button after the panel's name says Ready to download, then Ready to install, and the panel restarts into the new build.
- When connecting takes longer than expected, 15 seconds for OpenVPN and 8 for the others, a note above the slider says so.

## 0.3.1

- The panel has a search, opened with Ctrl+K or from the sidebar, that finds users, servers, pages and actions as you type and completes the best match with Tab.
- Panel servers can carry their OpenVPN login, so Leonida connects without asking for it.
- Each panel server can let Leonida download updates while connected through it.
- WireGuard: add `.conf` files, their text or `wireguard://` links, in every tunnel mode and without a driver. The latency test is a real WireGuard handshake, and a WireGuard tab in Settings sets DNS, IPv6, packet size and keepalive. Panels take WireGuard servers too.
- Leonida Panel servers can be for one person, like a WireGuard file with one key. Add one straight from a user's window, and nobody else can be given it. The panel's pages also stay a comfortable width on large screens.
- Leonida Panel can let your xray servers count the data instead of Leonida. Choose it in Settings and give each VLESS, VMess or Trojan server its xray API address: each person gets a key of their own on it, their data is counted there every 30 seconds, and the key comes off when a limit is reached or the account ends.

## 0.3.0

- Leonida Panel: a small server you run yourself with Docker, to add servers, make accounts and choose which servers each one gets. It sets up in a few guided steps, adds servers from files or pasted links, and can change many users or servers at once.
- Sign in to a panel from Leonida with a username and password, or with the panel's sign-in link or QR code. Your servers are checked again whenever Leonida opens, connects or tests, and the session is kept in your system's password store. Your account shows its servers and end date, and you can change your password from Leonida.
- Data limits on the panel, for each user, each server and the whole panel. Leonida counts what it sends and receives through a panel's servers and reports it, and a server or account that runs out stops until the owner gives more.
- An account can be signed in on one device at a time. Signing in on another signs the first one out.
- Updates download on their own while the VPN is off, with a notification when one starts, and install on their own once Leonida has been unused for a few minutes. The update button is a white circle with its progress ring.
- The title bar shows only the name again, without the author's credit.

## 0.2.1

- When OpenVPN disconnects on its own, Leonida says so with a notification and opens with a choice to connect again.
- Closing the window always keeps Leonida in the tray, connected or not, and a notification says so once after each start of the computer. Quitting is still a choice in Settings.
- Leonida opens in the middle of the screen.
- The title bar credits the author and links to their GitHub profile.
- Removing a profile asks first, as removing a subscription does, and leaves nothing selected.

## 0.2.0

- Choose what OpenVPN covers too: everything, only some apps, or all but some.
- A settings page with six tabs that brings together V2Ray's and OpenVPN's options, from ports and DNS to routing rules.
- Connect on start, and reconnect by itself when a connection drops. When one drops, Leonida says why.
- Turning off "All apps" gives the internet back right away.
- The installer asks once, then replaces an installed Leonida and opens the new one.

## 0.1.0

- V2Ray (VLESS, VMess, Trojan, Shadowsocks) and OpenVPN profiles in one list.
- Subscriptions, with the data and days you have left.
- Every server's latency, tested when Leonida opens and after each refresh.
- Send browsers, all apps, or only the apps you choose through the VPN.
- OpenVPN installs with Leonida on Windows. Logins can be kept in the system's password store.
- Leonida, xray and OpenVPN update themselves in the background.
