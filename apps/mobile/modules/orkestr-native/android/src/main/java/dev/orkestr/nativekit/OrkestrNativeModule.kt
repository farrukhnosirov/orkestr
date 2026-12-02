// Orkestr native kit (2.1): Android Keystore keys and on-device speech recognition.
//
// Keys (ADR-0038 addendum):
//  * the biometric step-up key is a P-256 key generated INSIDE Android Keystore
//    (StrongBox when the device has one, else the TEE), non-exportable, bound to
//    BIOMETRIC_STRONG with no validity window: every signature runs through a
//    BiometricPrompt carrying the `Signature` as its CryptoObject;
//  * the device key DK (E2E handshakes) can be a Keystore key without user
//    authentication: it signs on every connection, also in the background.
// Signatures are `SHA256withECDSA` in DER (what the core's WebAuthn verifier
// takes; JS converts to P1363 for the E2E handshake). Public keys are returned as
// raw SEC1 uncompressed points; all binary values are base64url without padding.
package dev.orkestr.nativekit

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import android.security.keystore.UserNotAuthenticatedException
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.util.Base64
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import expo.modules.kotlin.Promise
import expo.modules.kotlin.exception.Exceptions
import expo.modules.kotlin.functions.Queues
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec

private const val ANDROID_KEYSTORE = "AndroidKeyStore"

class OrkestrNativeModule : Module() {
  private val context: Context
    get() = appContext.reactContext ?: throw Exceptions.ReactContextLost()

  private var prompt: BiometricPrompt? = null
  private var recognizer: SpeechRecognizer? = null
  private var speechPromise: Promise? = null
  private var speechPartial: String = ""

  override fun definition() = ModuleDefinition {
    Name("OrkestrNative")

    // ------------------------------------------------------------------ keys

    Function("keystoreInfo") {
      mapOf(
        "apiLevel" to Build.VERSION.SDK_INT,
        "strongBox" to hasStrongBox(),
        "biometricStrong" to (BiometricManager.from(context).canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS),
      )
    }

    AsyncFunction("generateKey") { alias: String, biometric: Boolean ->
      generateKey(alias, biometric)
    }

    AsyncFunction("keyInfo") { alias: String ->
      val ks = keyStore()
      val cert = ks.getCertificate(alias) ?: return@AsyncFunction null
      val priv = ks.getKey(alias, null) as? PrivateKey ?: return@AsyncFunction null
      mapOf("publicKey" to b64(sec1(cert.publicKey as ECPublicKey)), "securityLevel" to securityLevel(priv))
    }

    AsyncFunction("deleteKey") { alias: String ->
      val ks = keyStore()
      if (ks.containsAlias(alias)) ks.deleteEntry(alias)
    }

    /** Signs without user authentication (device key DK). */
    AsyncFunction("sign") { alias: String, data: String ->
      val sig = Signature.getInstance("SHA256withECDSA")
      sig.initSign(privateKey(alias))
      sig.update(unb64(data))
      b64(sig.sign())
    }

    /** Signs with a biometric-bound key behind a BiometricPrompt (step-up key). */
    AsyncFunction("signWithBiometric") { alias: String, data: String, title: String, subtitle: String, cancel: String, promise: Promise ->
      val activity = appContext.currentActivity as? FragmentActivity
      if (activity == null) {
        promise.reject("ERR_NO_ACTIVITY", "biometric prompt needs the app in the foreground", null)
        return@AsyncFunction
      }
      val sig = Signature.getInstance("SHA256withECDSA")
      try {
        sig.initSign(privateKey(alias))
      } catch (e: KeyPermanentlyInvalidatedException) {
        promise.reject("ERR_KEY_INVALIDATED", "the biometric enrollment changed; the step-up key is no longer usable", e)
        return@AsyncFunction
      } catch (e: UserNotAuthenticatedException) {
        promise.reject("ERR_KEY_INVALIDATED", "the step-up key cannot be used: ${e.message}", e)
        return@AsyncFunction
      } catch (e: Exception) {
        promise.reject("ERR_KEY", e.message ?: e.toString(), e)
        return@AsyncFunction
      }
      val payload = unb64(data)
      var settled = false
      fun settle(block: () -> Unit) {
        if (settled) return
        settled = true
        prompt = null
        block()
      }
      val callback = object : BiometricPrompt.AuthenticationCallback() {
        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
          settle {
            try {
              val s = result.cryptoObject?.signature ?: throw IllegalStateException("no crypto object")
              s.update(payload)
              promise.resolve(b64(s.sign()))
            } catch (e: Exception) {
              promise.reject("ERR_KEY", e.message ?: e.toString(), e)
            }
          }
        }

        override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
          settle { promise.reject("ERR_BIOMETRIC_DENIED", "$errString ($errorCode)", null) }
        }
        // onAuthenticationFailed = one unrecognised finger: the prompt stays open.
      }
      val p = BiometricPrompt(activity, ContextCompat.getMainExecutor(activity), callback)
      prompt = p
      val info = BiometricPrompt.PromptInfo.Builder()
        .setTitle(title)
        .apply { if (subtitle.isNotEmpty()) setSubtitle(subtitle) }
        .setNegativeButtonText(cancel)
        .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
        .setConfirmationRequired(false)
        .build()
      p.authenticate(info, BiometricPrompt.CryptoObject(sig))
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("cancelBiometric") {
      prompt?.cancelAuthentication()
      prompt = null
    }.runOnQueue(Queues.MAIN)

    // ---------------------------------------------------------------- speech

    AsyncFunction("speechAvailability") {
      val ctx = context
      val available = SpeechRecognizer.isRecognitionAvailable(ctx)
      val onDevice = Build.VERSION.SDK_INT >= 33 && SpeechRecognizer.isOnDeviceRecognitionAvailable(ctx)
      mapOf("available" to available, "onDevice" to onDevice, "apiLevel" to Build.VERSION.SDK_INT)
    }.runOnQueue(Queues.MAIN)

    /**
     * Listens once; resolves with the final transcript (`stopSpeech` ends the
     * utterance early). `preferOffline` uses the on-device recognizer when the
     * device has one (API 33+), else asks the default service to prefer offline.
     */
    AsyncFunction("startSpeech") { language: String, preferOffline: Boolean, promise: Promise ->
      if (speechPromise != null) {
        promise.reject("ERR_SPEECH_BUSY", "speech recognition is already running", null)
        return@AsyncFunction
      }
      if (ContextCompat.checkSelfPermission(context, android.Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
        promise.reject("ERR_SPEECH_PERMISSION", "microphone permission denied", null)
        return@AsyncFunction
      }
      val ctx = context
      val onDevice = preferOffline && Build.VERSION.SDK_INT >= 33 && SpeechRecognizer.isOnDeviceRecognitionAvailable(ctx)
      val r = when {
        onDevice -> SpeechRecognizer.createOnDeviceSpeechRecognizer(ctx)
        SpeechRecognizer.isRecognitionAvailable(ctx) -> SpeechRecognizer.createSpeechRecognizer(ctx)
        else -> {
          promise.reject("ERR_SPEECH_UNAVAILABLE", "no speech recognition service on this device", null)
          return@AsyncFunction
        }
      }
      recognizer = r
      speechPromise = promise
      speechPartial = ""
      r.setRecognitionListener(object : RecognitionListener {
        override fun onReadyForSpeech(params: Bundle?) {}
        override fun onBeginningOfSpeech() {}
        override fun onRmsChanged(rmsdB: Float) {}
        override fun onBufferReceived(buffer: ByteArray?) {}
        override fun onEndOfSpeech() {}
        override fun onEvent(eventType: Int, params: Bundle?) {}

        override fun onPartialResults(partialResults: Bundle?) {
          partialResults?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()?.let { speechPartial = it }
        }

        override fun onResults(results: Bundle?) {
          val text = results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull() ?: speechPartial
          finishSpeech { it.resolve(mapOf("text" to text, "onDevice" to onDevice)) }
        }

        override fun onError(error: Int) {
          if (error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT) {
            finishSpeech { it.resolve(mapOf("text" to speechPartial, "onDevice" to onDevice)) }
          } else {
            finishSpeech { it.reject("ERR_SPEECH", "speech recognition error $error", null) }
          }
        }
      })
      val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
        putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
        putExtra(RecognizerIntent.EXTRA_LANGUAGE, language)
        putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
        putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 1)
        if (preferOffline) putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)
      }
      r.startListening(intent)
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("stopSpeech") {
      recognizer?.stopListening()
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("cancelSpeech") {
      recognizer?.cancel()
      finishSpeech { it.reject("ERR_SPEECH_CANCELLED", "speech recognition cancelled", null) }
    }.runOnQueue(Queues.MAIN)

    OnDestroy {
      recognizer?.destroy()
      recognizer = null
    }
  }

  private fun finishSpeech(block: (Promise) -> Unit) {
    val p = speechPromise ?: return
    speechPromise = null
    recognizer?.destroy()
    recognizer = null
    block(p)
  }

  // ---------------------------------------------------------------- helpers

  private fun keyStore(): KeyStore = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }

  private fun privateKey(alias: String): PrivateKey =
    keyStore().getKey(alias, null) as? PrivateKey ?: throw IllegalStateException("no key $alias in Android Keystore")

  private fun hasStrongBox(): Boolean =
    Build.VERSION.SDK_INT >= 28 && context.packageManager.hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE)

  private fun generateKey(alias: String, biometric: Boolean): Map<String, Any> {
    val ks = keyStore()
    if (ks.containsAlias(alias)) ks.deleteEntry(alias)
    fun spec(strongBox: Boolean): KeyGenParameterSpec {
      val b = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
        .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
        .setDigests(KeyProperties.DIGEST_SHA256)
      if (biometric) {
        b.setUserAuthenticationRequired(true)
        if (Build.VERSION.SDK_INT >= 30) {
          b.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
        } else {
          @Suppress("DEPRECATION")
          b.setUserAuthenticationValidityDurationSeconds(-1)
        }
        b.setInvalidatedByBiometricEnrollment(true)
      }
      if (strongBox && Build.VERSION.SDK_INT >= 28) b.setIsStrongBoxBacked(true)
      return b.build()
    }
    val gen = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, ANDROID_KEYSTORE)
    val pair = if (hasStrongBox()) {
      try {
        gen.initialize(spec(true))
        gen.generateKeyPair()
      } catch (e: StrongBoxUnavailableException) {
        gen.initialize(spec(false))
        gen.generateKeyPair()
      }
    } else {
      gen.initialize(spec(false))
      gen.generateKeyPair()
    }
    return mapOf("publicKey" to b64(sec1(pair.public as ECPublicKey)), "securityLevel" to securityLevel(pair.private))
  }

  /** `strongbox` | `tee` | `software` | `unknown`. */
  private fun securityLevel(key: PrivateKey): String = try {
    val info = KeyFactory.getInstance(key.algorithm, ANDROID_KEYSTORE).getKeySpec(key, KeyInfo::class.java)
    if (Build.VERSION.SDK_INT >= 31) {
      when (info.securityLevel) {
        KeyProperties.SECURITY_LEVEL_STRONGBOX -> "strongbox"
        KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT -> "tee"
        KeyProperties.SECURITY_LEVEL_SOFTWARE -> "software"
        else -> "unknown"
      }
    } else {
      @Suppress("DEPRECATION")
      if (info.isInsideSecureHardware) "tee" else "software"
    }
  } catch (e: Exception) {
    "unknown"
  }

  private fun sec1(pub: ECPublicKey): ByteArray {
    fun fixed(v: java.math.BigInteger): ByteArray {
      val raw = v.toByteArray()
      val out = ByteArray(32)
      val src = if (raw.size > 32) raw.copyOfRange(raw.size - 32, raw.size) else raw
      System.arraycopy(src, 0, out, 32 - src.size, src.size)
      return out
    }
    return byteArrayOf(0x04) + fixed(pub.w.affineX) + fixed(pub.w.affineY)
  }

  private fun b64(b: ByteArray): String = Base64.encodeToString(b, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)

  private fun unb64(s: String): ByteArray = Base64.decode(s, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
}
