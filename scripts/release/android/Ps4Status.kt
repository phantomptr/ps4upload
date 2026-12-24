package com.phantomptr.ps4upload

// Copied into the Android project by scripts/release/android-postinit-patch.sh; edit it here.

import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.SocketTimeoutException

/** What a PS4 says about itself to one small UDP question, the one PS4s answer for Remote Play
 *  (engine/crates/ps4upload-core/src/ddp.rs asks the same): awake or in rest mode, and what runs.
 *  It only asks: a PS4 in rest mode stays there. Nothing secret is sent. */
object Ps4Status {
  const val AWAKE = 200
  const val REST = 620
  const val NO_ANSWER = 0

  /** Its state ([AWAKE], [REST], another code it gave, or [NO_ANSWER]) and the running game or app. */
  class Answer(val code: Int, val app: String)

  private const val PORT = 987
  private const val QUESTION = "SRCH * HTTP/1.1\ndevice-discovery-protocol-version:00020020\n\u0000"
  private const val TRIES = 3
  private const val WAIT_MS = 1500

  /** Asks the PS4 at `host`; a lost packet is asked again. Takes at most about five seconds. */
  fun ask(host: String, port: Int = PORT): Answer {
    val question = QUESTION.toByteArray()
    try {
      DatagramSocket().use { s ->
        s.soTimeout = WAIT_MS
        val to = InetAddress.getByName(host)
        val buf = ByteArray(2048)
        repeat(TRIES) {
          try {
            s.send(DatagramPacket(question, question.size, to, port))
            val p = DatagramPacket(buf, buf.size)
            s.receive(p)
            // Only what this PS4 says counts.
            if (p.address == to) read(String(p.data, 0, p.length, Charsets.UTF_8))?.let { return it }
          } catch (_: SocketTimeoutException) {
            // Asked again.
          }
        }
      }
    } catch (_: Exception) {
      // No network, or a name nobody knows.
    }
    return Answer(NO_ANSWER, "")
  }

  /** A reply's words, or null when it is not one of a PS4. */
  fun read(text: String): Answer? {
    val lines = text.split('\n').map { it.trim('\u0000', ' ', '\r') }
    val head = lines[0].split(' ')
    if (!head[0].startsWith("HTTP/")) return null
    val code = head.getOrNull(1)?.toIntOrNull()?.takeIf { it > 0 } ?: return null
    fun value(key: String) = lines.firstOrNull { it.startsWith("$key:") }?.substringAfter(':')?.trim().orEmpty()
    val type = value("host-type")
    if (type.isNotEmpty() && !type.equals("PS4", ignoreCase = true)) return null
    return Answer(code, value("running-app-name").filter { !it.isISOControl() }.take(80))
  }
}
