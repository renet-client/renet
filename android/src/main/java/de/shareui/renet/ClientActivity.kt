package de.shareui.renet

import android.content.ComponentName
import android.content.Intent
import android.content.ServiceConnection
import android.content.pm.ActivityInfo
import android.os.Bundle
import android.os.IBinder
import android.os.Messenger
import android.os.RemoteException
import androidx.core.content.ContextCompat
import org.libsdl.app.SDLActivity

public class ClientActivity : SDLActivity() {
	private var launchArguments: Array<String> = emptyArray()

	private val serverServiceMonitor: Any = Any()
	private var serverServiceMessenger: Messenger? = null
	private val serverServiceConnection: ServiceConnection = object : ServiceConnection {
		override fun onServiceConnected(name: ComponentName?, service: IBinder?) {
			synchronized(serverServiceMonitor) {
				serverServiceMessenger = Messenger(service)
			}
		}

		override fun onServiceDisconnected(name: ComponentName?) {
			synchronized(serverServiceMonitor) {
				serverServiceMessenger = null
			}
		}
	}

	override fun getLibraries(): Array<String> {
		return arrayOf("renet")
	}

	override fun onCreate(savedInstanceState: Bundle?) {
		requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE

		val currentIntent: Intent? = intent
		if (currentIntent != null) {
			val gfxBackend: String? = currentIntent.getStringExtra("gfx-backend")
			if (gfxBackend == "Vulkan") {
				launchArguments = arrayOf("gfx_backend Vulkan")
			}
		}

		super.onCreate(savedInstanceState)
	}

	override fun onDestroy() {
		super.onDestroy()
		synchronized(serverServiceMonitor) {
			if (serverServiceMessenger != null) {
				unbindService(serverServiceConnection)
			}
		}
	}

	override fun getArguments(): Array<String> {
		return launchArguments
	}

	override fun onUnhandledMessage(command: Int, param: Any?): Boolean {
		if (command == COMMAND_RESTART_APP) {
			restartApp()
			return true
		}
		return false
	}

	override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
		super.onActivityResult(requestCode, resultCode, data)
		if (requestCode == AssetTransfer.REQUEST_IMPORT_ASSETS) {
			AssetTransfer.handleActivityResult(this, resultCode, data)
		}
	}

	public fun importAssets(assetDir: String, isAudio: Boolean) {
		AssetTransfer.openImportPicker(this, assetDir, isAudio)
	}

	public fun exportAsset(sourcePath: String, displayName: String, isDir: Boolean) {
		AssetTransfer.exportAsset(this, sourcePath, displayName, isDir)
	}

	public fun isImportingAssets(): Boolean {
		return AssetTransfer.isImporting()
	}

	public fun takeAssetsImported(): Boolean {
		return AssetTransfer.takeImported()
	}

	public fun getImportProgressPermille(): Int {
		return AssetTransfer.getProgressPermille()
	}

	public fun getImportLabel(): String {
		return AssetTransfer.getLabel()
	}

	public fun takeImportError(): String {
		return AssetTransfer.takeError()
	}

	private fun restartApp() {
		val pkgName: String = packageName
		val launchIntent: Intent? = packageManager.getLaunchIntentForPackage(pkgName)
		val component: ComponentName? = launchIntent?.component
		if (component != null) {
			val restartIntent: Intent = Intent.makeRestartActivityTask(component)
			restartIntent.setPackage(pkgName)
			startActivity(restartIntent)
		}
	}

	// called from native code via android_main.cpp
	public fun startServer(arguments: Array<String>) {
		synchronized(serverServiceMonitor) {
			if (serverServiceMessenger != null) {
				return
			}
			val startIntent: Intent = ServerService.createStartIntent(this, arguments)
			ContextCompat.startForegroundService(this, startIntent)
			bindService(startIntent, serverServiceConnection, 0)
		}
	}

	// called from native code via android_main.cpp
	public fun executeCommand(command: String) {
		synchronized(serverServiceMonitor) {
			val messenger: Messenger = serverServiceMessenger ?: return
			try {
				messenger.send(ServerService.createExecuteCommandMessage(command))
			} catch (_: RemoteException) {
				// connection broken
				unbindService(serverServiceConnection)
			}
		}
	}

	// called from native code via android_main.cpp
	public fun isServerRunning(): Boolean {
		synchronized(serverServiceMonitor) {
			return serverServiceMessenger != null
		}
	}

	private companion object {
		private const val COMMAND_RESTART_APP: Int = SDLActivity.COMMAND_USER + 1
	}
}
