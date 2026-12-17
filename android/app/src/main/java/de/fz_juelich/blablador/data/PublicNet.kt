package de.fz_juelich.blablador.data

import okhttp3.Dns
import java.net.Inet4Address
import java.net.InetAddress
import java.net.UnknownHostException

/**
 * Which addresses a page fetch may reach, as in bla and the desktop app (shared/src/public_net.rs). A model can be led
 * to any address, so only the public internet counts: nothing on this device, its network or the provider's, and no
 * address that only names one of those in another form (IPv4 inside IPv6, 6to4, NAT64).
 */
object PublicNet {
    fun isPublic(address: InetAddress): Boolean {
        val b = address.address.map { it.toInt() and 0xff }
        return if (address is Inet4Address || b.size == 4) isPublicV4(b) else isPublicV6(b)
    }

    private fun isPublicV4(b: List<Int>): Boolean {
        val (a, x, c) = Triple(b[0], b[1], b[2])
        return !(a == 0 || a == 10 || (a == 100 && x in 64..127) || a == 127 || (a == 169 && x == 254) ||
            (a == 172 && x in 16..31) || (a == 192 && x == 0 && (c == 0 || c == 2)) || (a == 192 && x == 88 && c == 99) ||
            (a == 192 && x == 168) || (a == 198 && x in 18..19) || (a == 198 && x == 51 && c == 100) ||
            (a == 203 && x == 0 && c == 113) || a >= 224)
    }

    private fun isPublicV6(b: List<Int>): Boolean {
        val s = (0 until 8).map { (b[2 * it] shl 8) or b[2 * it + 1] }
        val v4 = { hi: Int, lo: Int -> listOf(hi shr 8, hi and 0xff, lo shr 8, lo and 0xff) }
        if (s.subList(0, 5).all { it == 0 } && s[5] == 0xffff) return isPublicV4(v4(s[6], s[7]))
        if (s.subList(0, 6).all { it == 0 }) return s[6] != 0 && isPublicV4(v4(s[6], s[7]))
        if (s[0] == 0x64 && s[1] == 0xff9b) return s.subList(2, 6).all { it == 0 } && isPublicV4(v4(s[6], s[7]))
        if (s[0] == 0x2002) return isPublicV4(v4(s[1], s[2]))
        return !((s[0] == 0x0100 && s.subList(1, 4).all { it == 0 }) || (s[0] == 0x2001 && s[1] < 0x0200) ||
            (s[0] == 0x2001 && s[1] == 0x0db8) || (s[0] == 0x3fff && s[1] < 0x1000) || (s[0] and 0xfe00) == 0xfc00 ||
            (s[0] and 0xffc0) == 0xfe80 || (s[0] and 0xffc0) == 0xfec0 || (s[0] and 0xff00) == 0xff00)
    }

    /**
     * Whether a host, as written in an address, may be fetched before it is looked up: no local names and no address
     * literal outside the public internet. A name passing this must still resolve to public addresses only.
     */
    fun isPublicHost(written: String): Boolean {
        val host = written.removePrefix("[").removeSuffix("]").trimEnd('.').lowercase()
        if (host.isEmpty() || host == "localhost" || listOf(".local", ".localhost", ".internal", ".lan", ".home.arpa", ".intranet", ".corp").any { host.endsWith(it) }) return false
        // Literals only: parsing a name here would look it up.
        if (':' in host) return runCatching { isPublic(InetAddress.getByName(host)) }.getOrDefault(false)
        val labels = host.split('.')
        if (labels.size == 4 && labels.all { it.isNotEmpty() && it.length <= 3 && it.all(Char::isDigit) && it.toInt() <= 255 && !(it.length > 1 && it[0] == '0') }) {
            return isPublicV4(labels.map { it.toInt() })
        }
        // A bare name resolves through local search domains; digits alone are an address in disguise.
        return labels.size > 1 && !labels.all { l -> if (l.startsWith("0x")) l.drop(2).all { it.isDigit() || it in 'a'..'f' } else l.isNotEmpty() && l.all(Char::isDigit) }
    }

    /** Looks a name up once and hands the connection only public addresses, so a name can't lead elsewhere after the check. */
    object PublicDns : Dns {
        override fun lookup(hostname: String): List<InetAddress> {
            val found = Dns.SYSTEM.lookup(hostname)
            if (found.isEmpty() || found.any { !isPublic(it) }) throw UnknownHostException("$hostname points to a local or private address; only public web pages can be read.")
            return found
        }
    }
}
