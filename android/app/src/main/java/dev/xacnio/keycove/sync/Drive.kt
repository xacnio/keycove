package dev.xacnio.keycove.sync

import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.security.SecureRandom

/**
 * Google Drive's hidden app folder (`drive.appdata`), the same calls as the desktop's
 * `keycove-drive`. Everything put there is already sealed by the vault key. Every call blocks.
 */
class Drive(private val token: String) {
    data class RemoteFile(val id: String, val name: String, val modified: String)

    /** Google answered with an error status. 401: the access token is no longer good. */
    class ApiError(val status: Int, message: String) : IOException("Drive $status: $message")

    private fun open(url: String, method: String): HttpURLConnection =
        (URL(url).openConnection() as HttpURLConnection).apply {
            requestMethod = method
            connectTimeout = 20_000
            readTimeout = 60_000
            setRequestProperty("Authorization", "Bearer $token")
        }

    private fun read(connection: HttpURLConnection): ByteArray {
        try {
            val status = connection.responseCode
            val stream = if (status in 200..299) connection.inputStream else connection.errorStream
            val body = stream?.use { input ->
                val out = ByteArrayOutputStream()
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    val count = input.read(buffer)
                    if (count < 0) break
                    out.write(buffer, 0, count)
                    if (out.size() > MAX_DOWNLOAD) throw IOException("Drive file too large")
                }
                out.toByteArray()
            } ?: ByteArray(0)
            if (status !in 200..299) {
                val message = runCatching { JSONObject(String(body)).getJSONObject("error").getString("message") }.getOrNull()
                throw ApiError(status, message ?: String(body).take(200))
            }
            return body
        } finally {
            connection.disconnect()
        }
    }

    private fun fileOf(json: JSONObject) = RemoteFile(json.getString("id"), json.getString("name"), json.optString("modifiedTime"))

    /** The signed-in account's address, for the settings. */
    fun email(): String {
        val body = read(open("$API/about?fields=${enc("user(emailAddress)")}", "GET"))
        return JSONObject(String(body)).optJSONObject("user")?.optString("emailAddress").orEmpty()
    }

    /** Files in the app folder whose names start with [prefix]. */
    fun list(prefix: String): List<RemoteFile> {
        val query = "name contains '${prefix.replace("'", "").replace("\\", "")}' and trashed = false"
        val files = mutableListOf<RemoteFile>()
        var pageToken: String? = null
        do {
            var url = "$API/files?spaces=appDataFolder&pageSize=200&fields=${enc("nextPageToken,files(id,name,modifiedTime)")}&q=${enc(query)}"
            pageToken?.let { url += "&pageToken=${enc(it)}" }
            val page = JSONObject(String(read(open(url, "GET"))))
            val array = page.optJSONArray("files")
            for (index in 0 until (array?.length() ?: 0)) {
                val file = fileOf(array!!.getJSONObject(index))
                if (file.name.startsWith(prefix)) files += file
            }
            pageToken = page.optString("nextPageToken").takeIf { it.isNotEmpty() }
        } while (pageToken != null)
        return files
    }

    fun download(id: String): ByteArray = read(open("$API/files/${enc(id)}?alt=media", "GET"))

    /** Creates [name], or overwrites the file [existing] in place. */
    fun upload(name: String, existing: String?, bytes: ByteArray): RemoteFile {
        val fields = enc("id,name,modifiedTime")
        val connection: HttpURLConnection
        val body: ByteArray
        if (existing != null) {
            // HttpURLConnection has no PATCH; Google takes the override header.
            connection = open("$UPLOAD/files/${enc(existing)}?uploadType=media&fields=$fields", "POST")
            connection.setRequestProperty("X-HTTP-Method-Override", "PATCH")
            connection.setRequestProperty("Content-Type", "application/octet-stream")
            body = bytes
        } else {
            val boundary = "keycove-" + ByteArray(16).also { SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(it) }
            val metadata = JSONObject().put("name", name).put("parents", org.json.JSONArray().put("appDataFolder"))
            val out = ByteArrayOutputStream(bytes.size + 512)
            out.write("--$boundary\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n$metadata\r\n--$boundary\r\nContent-Type: application/octet-stream\r\n\r\n".toByteArray())
            out.write(bytes)
            out.write("\r\n--$boundary--\r\n".toByteArray())
            connection = open("$UPLOAD/files?uploadType=multipart&fields=$fields", "POST")
            connection.setRequestProperty("Content-Type", "multipart/related; boundary=$boundary")
            body = out.toByteArray()
        }
        connection.doOutput = true
        connection.setFixedLengthStreamingMode(body.size)
        connection.outputStream.use { it.write(body) }
        return fileOf(JSONObject(String(read(connection))))
    }

    /** Deletes a file of the app folder for good. */
    fun delete(id: String) {
        read(open("$API/files/${enc(id)}", "DELETE"))
    }

    /** Withdraws Keycove's access at Google. Best effort. */
    fun revoke() {
        try {
            val connection = (URL("https://oauth2.googleapis.com/revoke?token=${enc(token)}").openConnection() as HttpURLConnection).apply {
                requestMethod = "POST"
                doOutput = true
                setFixedLengthStreamingMode(0)
                connectTimeout = 10_000
                readTimeout = 10_000
            }
            connection.outputStream.close()
            connection.responseCode
            connection.disconnect()
        } catch (_: Exception) {
        }
    }

    companion object {
        private const val API = "https://www.googleapis.com/drive/v3"
        private const val UPLOAD = "https://www.googleapis.com/upload/drive/v3"
        private const val MAX_DOWNLOAD = 256 * 1024 * 1024

        private fun enc(text: String): String = URLEncoder.encode(text, "UTF-8").replace("+", "%20")
    }
}
