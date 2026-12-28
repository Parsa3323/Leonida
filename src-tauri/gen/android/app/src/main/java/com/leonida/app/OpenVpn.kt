package com.leonida.app

import android.content.Context
import android.net.LocalServerSocket
import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.os.ParcelFileDescriptor
import android.system.Os
import java.io.File
import java.io.FileDescriptor
import java.util.LinkedList
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ExecutionException
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException

/**
 * OpenVPN on the phone. The OpenVPN program that comes with Leonida
 * (libovpnexec.so, built from OpenVPN's own sources) can't make a tunnel by
 * itself on Android, so it asks over its management socket, and this answers:
 * the addresses, routes and DNS servers go into Android's VPN, and the
 * tunnel's descriptor is passed back to it.
 */
object OpenVpn {
    /** OpenVPN wants a login or key password that's missing or wrong. */
    class NeedsLogin(val key: Boolean, message: String) : Exception(message)

    class Args(
        val config: String,
        val name: String,
        val username: String,
        val password: String,
        val keyPassword: String,
        /** For when the server doesn't send any. */
        val dns: List<String>,
        val mode: String,
        val apps: List<String>,
        /** Seconds to wait for it to connect. */
        val timeout: Int,
        /** The apps can change while it's connected. */
        val live: Boolean,
    )

    @Volatile private var process: Process? = null
    @Volatile private var socket: LocalSocket? = null
    @Volatile private var stopping = false
    @Volatile private var session: Session? = null

    /** Starts OpenVPN and waits until it's connected. Throws with why it isn't. */
    fun start(context: Context, args: Args) {
        stop()
        stopping = false
        val vpn = LeonidaVpn.service(context, args.name)
        val path = File(context.cacheDir, "openvpn-mgmt")
        path.delete()
        val local = LocalSocket()
        local.bind(LocalSocketAddress(path.absolutePath, LocalSocketAddress.Namespace.FILESYSTEM))
        val server = LocalServerSocket(local.fileDescriptor)

        val config = buildString {
            append("management ${path.absolutePath} unix\n")
            append("management-client\n")
            append("management-query-passwords\n")
            append("management-hold\n")
            append("machine-readable-output\n")
            append("ifconfig-nowarn\n")
            append(args.config)
            append("\n")
        }
        val lib = context.applicationInfo.nativeLibraryDir
        val pb = ProcessBuilder(File(lib, "libovpnexec.so").path, "--config", "stdin")
        pb.environment()["LD_LIBRARY_PATH"] = lib
        pb.environment()["TMPDIR"] = context.cacheDir.absolutePath
        pb.redirectErrorStream(true)
        val p = pb.start()
        process = p
        p.outputStream.use { it.write(config.toByteArray()) }

        val log = LinkedList<String>()
        val remember = { line: String ->
            synchronized(log) {
                log.add(line)
                if (log.size > 40) log.removeFirst()
            }
        }
        // Its own output, for when it stops before the management socket is up.
        Thread {
            try {
                p.inputStream.bufferedReader().forEachLine { remember(it) }
            } catch (_: Exception) {}
        }.start()

        val connected = CompletableFuture<Unit>()
        val session = Session(vpn, args, connected, remember)
        this.session = session
        // Nobody would ever connect to the socket if OpenVPN stopped.
        Thread {
            p.waitFor()
            try { server.close() } catch (_: Exception) {}
            try { local.close() } catch (_: Exception) {}
            if (!connected.isDone) {
                connected.completeExceptionally(IllegalStateException(why(log, "OpenVPN stopped before it connected")))
            } else if (!stopping && process === p) {
                process = null
                LeonidaVpn.close(hold = true)
                LeonidaVpn.onStopped?.invoke("OpenVPN stopped on its own")
            }
        }.start()
        Thread {
            try {
                val s = server.accept()
                socket = s
                try { server.close() } catch (_: Exception) {}
                session.run(s)
            } catch (e: Exception) {
                if (!connected.isDone) connected.completeExceptionally(e)
            }
        }.start()

        try {
            connected.get(args.timeout.coerceIn(10, 600).toLong(), TimeUnit.SECONDS)
        } catch (e: ExecutionException) {
            stop()
            throw e.cause ?: e
        } catch (e: TimeoutException) {
            stop()
            throw IllegalStateException(why(log, "OpenVPN couldn't connect to the server in time"))
        }
    }

    /** Other apps in the tunnel, without OpenVPN noticing. Throws if it stays as it was. */
    fun change(mode: String, apps: List<String>) {
        (session ?: throw IllegalStateException("Leonida isn't connected")).change(mode, apps)
    }

    /** The last line of OpenVPN's log that says what went wrong, after `plain`. */
    private fun why(log: LinkedList<String>, plain: String): String {
        val line = synchronized(log) {
            log.lastOrNull { l ->
                val low = l.lowercase()
                !low.contains("exiting due to fatal error") &&
                    listOf("error", "failed", "cannot", "could not", "unrecognized", "options error").any { low.contains(it) }
            }
        } ?: return plain
        // Management lines start with a time and flags, and OpenVPN's own
        // output with a time, microseconds and a flag word.
        val text = line.split(",", limit = 4).let { if (it.size == 4 && it[0].all(Char::isDigit)) it[3] else line }
            .split(" ").dropWhile { w -> w.isEmpty() || w.all { it.isDigit() || it == '.' } || Regex("[0-9a-f]{4}").matches(w) }
            .joinToString(" ")
            .removePrefix("Options error: ")
            .replace(Regex(" \\(2\\.[0-9][^)]*\\)$"), "")
        return "$plain. ${text.trim()}"
    }

    fun isOn(): Boolean = session != null

    /**
     * The phone is on another network, or nothing comes back. OpenVPN moves
     * its connection there, or makes it again where the server can't follow.
     * By itself it only notices after a minute or two.
     */
    fun renew(stuck: Boolean) {
        val s = session ?: return
        try {
            // Waiting to try again: now is the time.
            if (!s.release()) s.send(if (stuck) "signal SIGUSR1\n" else "network-change\n")
        } catch (_: Exception) {}
    }

    fun stop() {
        stopping = true
        session = null
        val s = socket
        socket = null
        try {
            s?.outputStream?.write("signal SIGTERM\n".toByteArray())
            s?.outputStream?.flush()
        } catch (_: Exception) {}
        val p = process
        process = null
        if (p != null) {
            if (!p.waitFor(2, TimeUnit.SECONDS)) p.destroy()
        }
        try { s?.close() } catch (_: Exception) {}
    }

    /** One run of OpenVPN, answering what it asks over the management socket. */
    private class Session(
        val vpn: LeonidaVpn,
        val args: Args,
        val connected: CompletableFuture<Unit>,
        val remember: (String) -> Unit,
    ) {
        lateinit var socket: LocalSocket
        val received = LinkedList<FileDescriptor>()
        var tun = LeonidaVpn.Tun()
        /** What the open tunnel was made from, to make it again with other apps. */
        private var opened: LeonidaVpn.Tun? = null
        private var mode = args.mode
        private var apps = args.apps
        var loginSent = false
        var keySent = false

        @Synchronized
        fun change(mode: String, apps: List<String>) {
            val t = opened ?: throw IllegalStateException("Leonida isn't connected")
            vpn.retun(args.name, t, mode, apps)
            this.mode = mode
            this.apps = apps
        }

        /** The tunnel OpenVPN asked for. Gives what OpenVPN gets. */
        @Synchronized
        private fun openTunnel(): ParcelFileDescriptor {
            val pfd = vpn.tun(args.name, tun, mode, apps)
            if (!args.live) return pfd
            opened = tun
            return vpn.relay()
        }

        @Synchronized
        fun send(line: String) {
            socket.outputStream.write(line.toByteArray())
            socket.outputStream.flush()
        }

        fun run(s: LocalSocket) {
            socket = s
            val input = s.inputStream
            val buffer = ByteArray(4096)
            var pending = ""
            send("version 3\n")
            while (true) {
                val n = input.read(buffer)
                if (n < 0) return
                s.ancillaryFileDescriptors?.let { received.addAll(it) }
                pending += String(buffer, 0, n, Charsets.UTF_8)
                while (true) {
                    val end = pending.indexOf('\n')
                    if (end < 0) break
                    val line = pending.substring(0, end).trimEnd('\r')
                    pending = pending.substring(end + 1)
                    try {
                        handle(line)
                    } catch (e: Exception) {
                        if (!connected.isDone) connected.completeExceptionally(e)
                        send("signal SIGTERM\n")
                    }
                }
            }
        }

        fun handle(line: String) {
            when {
                line.startsWith(">HOLD:") -> hold(line.substringAfterLast(':').trim().toLongOrNull() ?: 0)
                line.startsWith(">PASSWORD:") -> password(line.removePrefix(">PASSWORD:"))
                line.startsWith(">NEED-OK:") -> need(line.removePrefix(">NEED-OK:"))
                line.startsWith(">STATE:") -> state(line.removePrefix(">STATE:"))
                line.startsWith(">LOG:") -> remember(line.removePrefix(">LOG:"))
                line.startsWith(">FATAL:") -> remember(line.removePrefix(">FATAL:"))
                line.startsWith("PROTECTFD:") -> protect()
            }
        }

        /** When OpenVPN last went on, and whether it waits to. */
        private var went = 0L
        @Volatile private var held = false

        /**
         * OpenVPN is ready to connect, and says how many seconds it would
         * wait. The first try after a while goes at once. One after another,
         * like without internet, they wait, or they'd never stop.
         */
        private fun hold(seconds: Long) {
            held = true
            val since = android.os.SystemClock.elapsedRealtime() - went
            if (went == 0L || since > 5000) {
                release()
                return
            }
            Thread {
                Thread.sleep(seconds.coerceIn(1, 8) * 1000)
                try { release() } catch (_: Exception) {}
            }.start()
        }

        /** Whether it was waiting. */
        @Synchronized
        fun release(): Boolean {
            if (!held) return false
            held = false
            went = android.os.SystemClock.elapsedRealtime()
            send("state on\nhold release\n")
            return true
        }

        fun password(what: String) {
            if (what.startsWith("Auth-Token:")) return
            val key = what.contains("'Private Key'")
            if (what.startsWith("Verification Failed")) {
                throw NeedsLogin(key, if (key) "The key's password is wrong" else "The username or password is wrong")
            }
            if (!what.startsWith("Need")) return
            val clean = { s: String -> !s.contains('\n') && !s.contains('\r') }
            if (key) {
                if (args.keyPassword.isEmpty() || keySent || !clean(args.keyPassword)) throw NeedsLogin(true, "This profile's key needs its password")
                keySent = true
                send("password \"Private Key\" ${quote(args.keyPassword)}\n")
            } else {
                if (args.password.isEmpty() || loginSent || !clean(args.password) || !clean(args.username)) {
                    throw NeedsLogin(false, if (loginSent) "The username or password is wrong" else "This server needs a username and password")
                }
                loginSent = true
                if (what.contains("username/")) send("username \"Auth\" ${quote(args.username)}\n")
                send("password \"Auth\" ${quote(args.password)}\n")
            }
        }

        fun state(s: String) {
            val parts = s.split(",")
            when (parts.getOrNull(1)) {
                "CONNECTED" -> {
                    // A failed connection still reaches CONNECTED, with an error.
                    if (parts.getOrNull(2) == "SUCCESS") {
                        // It may ask again when it reconnects later, and it's
                        // the same right answer then.
                        loginSent = false
                        keySent = false
                        connected.complete(Unit)
                    } else if (!connected.isDone) connected.completeExceptionally(IllegalStateException("OpenVPN connected, but setting up the tunnel failed"))
                }
                "EXITING" -> if (!connected.isDone) {
                    connected.completeExceptionally(IllegalStateException(
                        when (parts.getOrNull(2)) {
                            "auth-failure" -> "The server didn't accept the login"
                            else -> "OpenVPN stopped before it connected"
                        }
                    ))
                }
            }
        }

        /** Keep a socket OpenVPN made out of the tunnel, so it reaches the server directly. */
        fun protect() {
            val fd = received.pollFirst() ?: return
            try {
                ParcelFileDescriptor.dup(fd).use { vpn.protect(it.fd) }
            } finally {
                try { Os.close(fd) } catch (_: Exception) {}
            }
        }

        fun need(what: String) {
            val name = what.substringAfter('\'').substringBefore('\'')
            val extra = what.substringAfter(':', "").trim()
            var answer = "ok"
            when (name) {
                "PROTECTFD" -> protect()
                "DNSSERVER", "DNS6SERVER" -> tun.dns.add(extra)
                "DNSDOMAIN" -> tun.domains.add(extra)
                "ROUTE" -> {
                    // network netmask gateway [dev interface]
                    val p = extra.split(" ")
                    val throughTunnel = p.size < 5 || p[4].startsWith("tun")
                    if (p.size >= 2 && throughTunnel) tun.routes.add(p[0] to prefix(p[1]))
                }
                "ROUTE6" -> {
                    val p = extra.split(" ")[0].split("/")
                    if (p.size == 2) tun.routes6.add(p[0] to p[1].toInt())
                }
                "IFCONFIG" -> {
                    // local netmask-or-peer mtu topology
                    val p = extra.split(" ")
                    tun.address = p[0]
                    tun.prefix = when {
                        p.getOrNull(1)?.startsWith("255.") == true -> prefix(p[1])
                        p.getOrNull(3) == "net30" -> 30
                        else -> 32
                    }
                    p.getOrNull(2)?.toIntOrNull()?.let { tun.mtu = it }
                }
                "IFCONFIG6" -> {
                    val p = extra.split(" ")
                    val a = p[0].split("/")
                    if (a.size == 2) tun.address6 = a[0] to a[1].toInt()
                    p.getOrNull(1)?.toIntOrNull()?.let { tun.mtu = it }
                }
                "PERSIST_TUN_ACTION" -> answer = "OPEN_BEFORE_CLOSE"
                "OPENTUN" -> {
                    if (extra != "tun") {
                        send("needok 'OPENTUN' cancel\n")
                        throw IllegalStateException("This profile uses a network bridge (tap), which Android can't make. Only tun profiles work on phones")
                    }
                    if (tun.dns.isEmpty()) tun.dns.addAll(args.dns)
                    val pfd = openTunnel()
                    synchronized(this) {
                        socket.setFileDescriptorsForSend(arrayOf(pfd.fileDescriptor))
                        send("needok 'OPENTUN' ok\n")
                        socket.setFileDescriptorsForSend(null)
                    }
                    // OpenVPN has its own copy of the relay's end now.
                    if (args.live) pfd.close()
                    // The next tunnel starts from what OpenVPN tells it then.
                    tun = LeonidaVpn.Tun().also {
                        it.address = tun.address
                        it.prefix = tun.prefix
                        it.address6 = tun.address6
                        it.mtu = tun.mtu
                    }
                    return
                }
                else -> return
            }
            send("needok '$name' $answer\n")
        }

        fun prefix(mask: String): Int =
            mask.split(".").mapNotNull { it.toIntOrNull() }.sumOf { Integer.bitCount(it) }

        fun quote(s: String): String = "\"" + s.replace("\\", "\\\\").replace("\"", "\\\"") + "\""
    }
}
