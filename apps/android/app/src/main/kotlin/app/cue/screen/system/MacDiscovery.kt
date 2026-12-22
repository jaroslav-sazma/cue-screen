package app.cue.screen.system

import android.content.Context
import android.net.nsd.DiscoveryRequest
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.util.Log
import app.cue.screen.screencore.DiscoveredMac
import app.cue.screen.screencore.Discovery
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import java.util.concurrent.Executor
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.coroutines.resume

// The Macs that offer Screen Sharing on the local network, through the system's picker: the user
// chooses one there, the app sees only that one, and needs no local network permission for it
// (DiscoveryRequest.FLAG_SHOW_PICKER, Android 17). The picker resolves the service it hands back.
// Nothing listens once the user has chosen, dismissed the picker or left the screen, and the wait
// is bounded besides. NSD has no counterpart of macOS's wake on resolve, so a lookup wakes nothing.
class MacDiscovery(context: Context) {

    private val nsd = context.getSystemService(NsdManager::class.java)

    sealed interface Result {
        data class Found(val mac: DiscoveredMac) : Result

        // Dismissed, or the wait ran out.
        data object None : Result

        // The system refused the request, or the Mac it handed back cannot be reached.
        data object Failed : Result
    }

    suspend fun pick(): Result {
        val manager = nsd ?: return Result.Failed
        val request = DiscoveryRequest.Builder(Discovery.SERVICE_TYPE)
            .setFlags(DiscoveryRequest.FLAG_SHOW_PICKER)
            .build()
        return withTimeoutOrNull(PICKER_TIMEOUT_MILLIS) { pick(manager, request) } ?: Result.None
    }

    private suspend fun pick(manager: NsdManager, request: DiscoveryRequest): Result {
        var registered: NsdManager.ServiceInfoCallback? = null
        return try {
            suspendCancellableCoroutine { continuation ->
                val answered = AtomicBoolean(false)
                fun answer(result: Result) {
                    if (answered.compareAndSet(false, true)) continuation.resume(result)
                }
                val callback = object : NsdManager.ServiceInfoCallback {
                    override fun onServiceUpdated(serviceInfo: NsdServiceInfo) = answer(found(serviceInfo))

                    override fun onServiceLost() = Unit

                    override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) {
                        Log.w(TAG, "The picker of Macs did not start: $errorCode")
                        answer(Result.Failed)
                    }

                    // The user dismissed the picker without choosing.
                    override fun onServiceInfoCallbackUnregistered() = answer(Result.None)
                }
                // A system without the picker, or one that does not let the app use it, refuses
                // the request at once.
                fun refused(cause: Exception) {
                    Log.w(TAG, "The picker of Macs was refused (${cause::class.java.simpleName})")
                    answer(Result.Failed)
                }
                try {
                    manager.registerServiceInfoCallback(request, DIRECT, callback)
                    registered = callback
                } catch (cause: IllegalArgumentException) {
                    refused(cause)
                } catch (cause: SecurityException) {
                    refused(cause)
                } catch (cause: UnsupportedOperationException) {
                    refused(cause)
                }
            }
        } finally {
            registered?.let { unregister(manager, it) }
        }
    }

    private fun found(info: NsdServiceInfo): Result {
        val addresses = info.hostAddresses.mapNotNull { it.hostAddress }
        return Discovery.mac(info.serviceName, info.hostname, addresses, info.port)
            ?.let(Result::Found) ?: Result.Failed
    }

    private fun unregister(manager: NsdManager, callback: NsdManager.ServiceInfoCallback) {
        try {
            manager.unregisterServiceInfoCallback(callback)
        } catch (_: IllegalArgumentException) {
            // Unregistered already: the picker unregisters it once the user has chosen.
        }
    }

    private companion object {
        const val TAG = "CueScreen"
        const val PICKER_TIMEOUT_MILLIS = 120_000L

        // The callbacks only resume a continuation, which hands its result to the caller's thread.
        val DIRECT = Executor(Runnable::run)
    }
}
