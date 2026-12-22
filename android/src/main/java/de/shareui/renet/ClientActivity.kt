package de.shareui.renet

import android.content.ComponentName
import android.content.Intent
import android.content.ServiceConnection
import android.content.pm.ActivityInfo
import android.os.Build
import android.os.Bundle
import android.os.IBinder
import android.os.Looper
import android.os.Messenger
import android.os.RemoteException
import android.util.DisplayMetrics
import android.view.Display
import android.view.Surface
import android.view.WindowManager
import androidx.core.content.ContextCompat
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.abs
import kotlin.math.roundToInt
import org.libsdl.app.SDLActivity

public class ClientActivity : SDLActivity() {
	private var launchArguments: Array<String> = emptyArray()
	private var targetSurfaceWidth: Int = 0
	private var targetSurfaceHeight: Int = 0
	private var targetRefreshRate: Int = 0
	@Volatile
	private var pendingSurfaceLatch: CountDownLatch? = null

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

	override fun onResume() {
		super.onResume()
		reapplyDisplaySettings()
	}

	override fun onWindowFocusChanged(hasFocus: Boolean) {
		super.onWindowFocusChanged(hasFocus)
		if (hasFocus) {
			reapplyDisplaySettings()
		}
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

	public fun getDisplayWidth(): Int {
		return nativeLandscapeSize().first
	}

	public fun getDisplayHeight(): Int {
		return nativeLandscapeSize().second
	}

	public fun getSupportedRefreshRates(): IntArray {
		val rates = LinkedHashSet<Int>()
		val activeDisplay: Display? = currentDisplay()
		if (activeDisplay != null) {
			val modes: Array<Display.Mode> = activeDisplay.supportedModes
			for (i in modes.indices) {
				val hz: Int = modes[i].refreshRate.roundToInt()
				if (hz > 0) {
					rates.add(hz)
				}
			}
			val currentHz: Int = activeDisplay.refreshRate.roundToInt()
			if (currentHz > 0) {
				rates.add(currentHz)
			}
		}
		if (rates.isEmpty()) {
			rates.add(60)
		}
		return rates.sortedDescending().toIntArray()
	}

	public fun getCurrentRefreshRate(): Int {
		if (targetRefreshRate > 0) {
			return targetRefreshRate
		}
		return getSupportedRefreshRates().firstOrNull() ?: 60
	}

	public fun applyDisplayMode(width: Int, height: Int, refreshRate: Int): Boolean {
		val safeWidth: Int = maxOf(1, width)
		val safeHeight: Int = maxOf(1, height)
		val maxHz: Int = getSupportedRefreshRates().firstOrNull() ?: 60
		val desiredHz: Int = if (refreshRate > 0) refreshRate else maxHz

		targetSurfaceWidth = safeWidth
		targetSurfaceHeight = safeHeight
		targetRefreshRate = desiredHz

		var sizeChangeLatch: CountDownLatch? = null
		val applyLatch = CountDownLatch(1)
		val applyAction = Runnable {
			try {
				applyWindowRefreshRate(desiredHz)
				val surfaceView = mSurface
				if (surfaceView != null) {
					val holder = surfaceView.holder
					val frame = holder.surfaceFrame
					val viewW: Int = surfaceView.width
					val viewH: Int = surfaceView.height
					val useLayoutSize: Boolean = viewW > 0 && viewH > 0 && safeWidth == viewW && safeHeight == viewH
					val needsResize: Boolean = frame.width() != safeWidth || frame.height() != safeHeight
					if (needsResize) {
						val latch = CountDownLatch(1)
						pendingSurfaceLatch = latch
						sizeChangeLatch = latch
						if (useLayoutSize) {
							holder.setSizeFromLayout()
						} else {
							holder.setFixedSize(safeWidth, safeHeight)
						}
					}
				}
			} finally {
				applyLatch.countDown()
			}
		}

		if (Looper.myLooper() == Looper.getMainLooper()) {
			applyAction.run()
		} else {
			runOnUiThread(applyAction)
			applyLatch.await(500, TimeUnit.MILLISECONDS)
			sizeChangeLatch?.await(400, TimeUnit.MILLISECONDS)
			pendingSurfaceLatch = null
		}
		return true
	}

	public fun onSurfaceChanged(width: Int, height: Int, fallbackRefreshRate: Float): Float {
		val desiredHz: Int = targetRefreshRate
		if (desiredHz > 0) {
			applySurfaceFrameRate(desiredHz)
		}
		val latch: CountDownLatch? = pendingSurfaceLatch
		if (latch != null && (targetSurfaceWidth <= 0 || (targetSurfaceWidth == width && targetSurfaceHeight == height))) {
			latch.countDown()
		}
		return if (desiredHz > 0) desiredHz.toFloat() else fallbackRefreshRate
	}

	private fun currentDisplay(): Display? {
		if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
			val activityDisplay: Display? = display
			if (activityDisplay != null) {
				return activityDisplay
			}
		}
		@Suppress("DEPRECATION")
		return windowManager.defaultDisplay
	}

	private fun nativeLandscapeSize(): Pair<Int, Int> {
		val surfaceView = mSurface
		if (surfaceView != null && surfaceView.width > 0 && surfaceView.height > 0) {
			val w: Int = surfaceView.width
			val h: Int = surfaceView.height
			return maxOf(w, h) to minOf(w, h)
		}
		val activeDisplay: Display? = currentDisplay()
		if (activeDisplay != null) {
			val mode: Display.Mode = activeDisplay.mode
			val w: Int = mode.physicalWidth
			val h: Int = mode.physicalHeight
			if (w > 0 && h > 0) {
				return maxOf(w, h) to minOf(w, h)
			}
			val metrics = DisplayMetrics()
			@Suppress("DEPRECATION")
			activeDisplay.getRealMetrics(metrics)
			if (metrics.widthPixels > 0 && metrics.heightPixels > 0) {
				return maxOf(metrics.widthPixels, metrics.heightPixels) to minOf(metrics.widthPixels, metrics.heightPixels)
			}
		}
		return 1280 to 720
	}

	private fun selectBestDisplayMode(modes: Array<Display.Mode>, desiredHz: Int): Display.Mode? {
		if (modes.isEmpty()) {
			return null
		}
		val activeMode: Display.Mode? = currentDisplay()?.mode
		val targetArea: Int = if (activeMode != null) {
			activeMode.physicalWidth * activeMode.physicalHeight
		} else {
			modes.maxOf { it.physicalWidth * it.physicalHeight }
		}
		var best: Display.Mode? = null
		var bestDiff: Float = Float.MAX_VALUE
		for (i in modes.indices) {
			val mode: Display.Mode = modes[i]
			val sameSize: Boolean = mode.physicalWidth * mode.physicalHeight == targetArea
			if (!sameSize && best != null && best.physicalWidth * best.physicalHeight == targetArea) {
				continue
			}
			val diff: Float = if (desiredHz > 0) {
				abs(mode.refreshRate - desiredHz.toFloat())
			} else {
				-mode.refreshRate
			}
			val replace: Boolean = when {
				best == null -> true
				sameSize && best.physicalWidth * best.physicalHeight != targetArea -> true
				diff < bestDiff - 0.05f -> true
				abs(diff - bestDiff) <= 0.05f && mode.refreshRate > best.refreshRate -> true
				else -> false
			}
			if (replace) {
				best = mode
				bestDiff = diff
			}
		}
		return best
	}

	private fun applySurfaceFrameRate(desiredHz: Int) {
		if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || desiredHz <= 0) {
			return
		}
		val surface: Surface = mSurface?.holder?.surface ?: return
		if (!surface.isValid) {
			return
		}
		try {
			surface.setFrameRate(
				desiredHz.toFloat(),
				Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE,
				Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS,
			)
		} catch (_: Throwable) {
			// unsupported oem frame rate hint
		}
	}

	private fun applyWindowRefreshRate(desiredHz: Int) {
		val activeDisplay: Display? = currentDisplay()
		if (activeDisplay != null) {
			val bestMode: Display.Mode? = selectBestDisplayMode(activeDisplay.supportedModes, desiredHz)
			if (bestMode != null) {
				val params: WindowManager.LayoutParams = window.attributes
				if (params.preferredDisplayModeId != bestMode.modeId) {
					params.preferredDisplayModeId = bestMode.modeId
					window.attributes = params
				}
			}
		}
		applySurfaceFrameRate(desiredHz)
	}

	private fun reapplyDisplaySettings() {
		if (targetRefreshRate <= 0 && (targetSurfaceWidth <= 0 || targetSurfaceHeight <= 0)) {
			return
		}
		if (targetRefreshRate > 0) {
			applyWindowRefreshRate(targetRefreshRate)
		}
		val surfaceView = mSurface ?: return
		val targetW: Int = targetSurfaceWidth
		val targetH: Int = targetSurfaceHeight
		if (targetW > 0 && targetH > 0) {
			val holder = surfaceView.holder
			val frame = holder.surfaceFrame
			if (frame.width() != targetW || frame.height() != targetH) {
				if (surfaceView.width == targetW && surfaceView.height == targetH) {
					holder.setSizeFromLayout()
				} else {
					holder.setFixedSize(targetW, targetH)
				}
			}
		}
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
