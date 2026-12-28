package com.leonida.app

import android.content.Context
import android.content.Intent
import androidx.annotation.RequiresApi
import androidx.appfunctions.AppFunctionAppUnknownException
import androidx.appfunctions.AppFunctionDeclaration
import androidx.appfunctions.AppFunctionElementNotFoundException
import androidx.appfunctions.AppFunctionNotSupportedException
import androidx.appfunctions.AppFunctionPermissionRequiredException
import androidx.appfunctions.AppFunctionSerializable
import androidx.appfunctions.AppFunctionService
import androidx.appfunctions.AppFunctionServiceEntryPoint
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import java.util.Locale

/** Whether the VPN is connected, and through which server. */
@AppFunctionSerializable(isDescribedByKDoc = true)
data class VpnStatus(
  /** True while the VPN is connected. */
  val connected: Boolean,
  /** The name of the server in use, or null while not connected. */
  val server: String?,
  /** For how many minutes it has been connected, or 0 while not connected. */
  val minutes: Int,
)

/** A saved VPN server. */
@AppFunctionSerializable(isDescribedByKDoc = true)
data class VpnServer(
  /** The server's name, as shown in Leonida. */
  val name: String,
  /** The country the server is in, in English, or null when it's not known. */
  val country: String?,
  /** The server's protocol, like VLESS, WireGuard or OpenVPN. */
  val protocol: String,
)

/**
 * What Android's assistants, like Gemini, can do with Leonida: connect,
 * disconnect, say whether it's connected and name the servers. All of it
 * happens without opening Leonida. Android lets only the phone's own
 * assistants call these, and they never get an address, a login or a link.
 */
@RequiresApi(36)
@AppFunctionServiceEntryPoint(serviceName = "AssistantService", appFunctionXmlFileName = "assistant")
abstract class Assistant : AppFunctionService() {
  /**
   * Connects the VPN, or switches it to another server.
   *
   * @param server The name of a saved server, or a country in English, like "Germany". Leave it out for the server used last.
   * @return Whether the VPN is connected now, and through which server.
   */
  @AppFunctionDeclaration(isDescribedByKDoc = true)
  suspend fun connect(server: String? = null): VpnStatus = withContext(Dispatchers.IO) {
    val context = applicationContext
    val saved = Saved.all(context)
    if (saved.isEmpty()) throw AppFunctionElementNotFoundException("Leonida has no servers yet. Add one in Leonida first.")
    if (Critical.blocks(context)) throw AppFunctionNotSupportedException("${Critical.BLOCKED}. Open Leonida to see how far it is.")
    val asked = server?.trim().orEmpty()
    if (asked.isEmpty() && LeonidaVpn.isOn()) return@withContext now()
    val last = Outside.picked(context)
    val to = if (asked.isEmpty()) saved.find { it.id == last } ?: saved.first()
    else Saved.find(saved, asked, Outside.current(context), Outside.pings(context).let { times -> { id -> times.optInt(id, 0) } })
      ?: throw AppFunctionElementNotFoundException("No saved server matches \"$asked\".")
    if (LeonidaVpn.isUsing(context, to.id)) return@withContext now()
    // It may ask for a login, which only Leonida itself can.
    if (to.protocol == "OpenVPN") throw AppFunctionNotSupportedException("${to.name} is an OpenVPN server. Those connect from inside Leonida.")
    if (!LeonidaVpn.canQuick(context)) throw AppFunctionPermissionRequiredException("Android hasn't allowed Leonida's VPN yet. Connect once in Leonida, then this works.")

    LeonidaVpn.problem = null
    Outside.pick(context, to.id)
    context.startForegroundService(Intent(context, LeonidaVpn::class.java).setAction(LeonidaVpn.QUICK).putExtra("id", to.id))
    repeat(60) {
      delay(250)
      LeonidaVpn.problem?.let { throw AppFunctionAppUnknownException(it) }
      if (LeonidaVpn.isUsing(context, to.id) && !Outside.connecting) return@withContext now()
    }
    throw AppFunctionAppUnknownException("${to.name} is taking long to connect.")
  }

  /**
   * Disconnects the VPN.
   *
   * @return Whether the VPN is still connected.
   */
  @AppFunctionDeclaration(isDescribedByKDoc = true)
  suspend fun disconnect(): VpnStatus = withContext(Dispatchers.IO) {
    if (LeonidaVpn.isOn() || Outside.connecting) {
      applicationContext.startService(Intent(applicationContext, LeonidaVpn::class.java).setAction(LeonidaVpn.DISCONNECT))
      for (i in 0 until 20) {
        if (!LeonidaVpn.isOn() && !Outside.connecting) break
        delay(100)
      }
    }
    now()
  }

  /**
   * Tells whether the VPN is connected, through which server and for how long.
   *
   * @return The state of the VPN.
   */
  @AppFunctionDeclaration(isDescribedByKDoc = true)
  suspend fun getStatus(): VpnStatus = now()

  /**
   * Lists the saved VPN servers by name, with their countries.
   *
   * @return The saved servers, in the order Leonida shows them.
   */
  @AppFunctionDeclaration(isDescribedByKDoc = true)
  suspend fun listServers(): List<VpnServer> = withContext(Dispatchers.IO) {
    Saved.all(applicationContext).map { VpnServer(it.name, it.countryName, it.protocol) }
  }

  private fun now(): VpnStatus {
    val on = LeonidaVpn.isOn()
    return VpnStatus(on, if (on) Saved.name(LeonidaVpn.server()).ifEmpty { null } else null,
      if (on) ((System.currentTimeMillis() - LeonidaVpn.since()) / 60_000).toInt() else 0)
  }
}

/** A server Leonida saved, as far as an assistant needs to know it. */
class Saved(val id: String, val name: String, val country: String?, val protocol: String) {
  val countryName: String? get() = country?.let { Locale("", it).getDisplayCountry(Locale.ENGLISH) }?.ifEmpty { null }

  companion object {
    fun all(context: Context): List<Saved> {
      val list = org.json.JSONArray(Native.servers(LeonidaVpn.quickDir(context) ?: context.applicationInfo.dataDir))
      return (0 until list.length()).map { list.getJSONObject(it) }.filter { it.has("id") }.map { s ->
        val protocol = s.optString("protocol")
        Saved(s.optString("id"), s.optString("name").ifBlank { protocol }.ifBlank { "Server" },
          if (s.isNull("country")) null else s.optString("country").take(2).uppercase(Locale.ROOT).ifEmpty { null }, protocol)
      }
    }

    /**
     * The server someone means: by its name, by its country, or by a part of
     * its name. Of several, the one in use, or else the fastest one measured.
     * `ping` is in ms, 0 when not measured and -1 when it didn't answer.
     */
    fun find(saved: List<Saved>, asked: String, current: String, ping: (String) -> Int): Saved? {
      val want = plain(asked)
      if (want.isEmpty()) return null
      val fits = saved.filter { plain(it.name) == want }
        .ifEmpty { saved.filter { it.country != null && (plain(it.countryName ?: "") == want || it.country.lowercase(Locale.ROOT) == want || plain(Locale("", it.country).displayCountry) == want) } }
        .ifEmpty { saved.filter { " ${plain(it.name)} ".contains(" $want ") } }
        .ifEmpty { saved.filter { want.length > 2 && plain(it.name).contains(want) } }
      return fits.find { it.id == current }
        // OpenVPN's connect only inside Leonida, so another one goes first.
        ?: fits.minByOrNull { s -> (if (s.protocol == "OpenVPN") 1_000_000 else 0) + ping(s.id).let { if (it > 0) it else if (it == 0) 90_000 else 99_000 } }
    }

    /** A name without its flag and other signs, as Leonida shows it. */
    fun name(s: String): String = s.replace(Regex("[\\p{So}\\p{Sk}\\uFE0F\\u200D|•·]+"), " ").trim().replace(Regex("\\s+"), " ")

    /** Only letters and numbers, in lowercase, so "New-York 1" and "new york 1" are the same. */
    private fun plain(s: String): String = s.lowercase(Locale.ROOT).replace(Regex("[^\\p{L}\\p{N}]+"), " ").trim()
  }
}
