package de.shareui.renet

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Message
import android.os.Messenger
import android.widget.Toast
import androidx.core.app.NotificationCompat
import androidx.core.app.RemoteInput
import androidx.core.app.ServiceCompat
import java.io.File

public class ServerService : Service() {
	private inner class IncomingHandler(context: Context) : Handler(context.mainLooper) {
		override fun handleMessage(message: Message) {
			when (message.what) {
				MESSAGE_CODE_EXECUTE_COMMAND -> {
					val command: String? = message.data.getString(MESSAGE_EXTRA_COMMAND)
					if (command != null) {
						executeCommand(command)
					}
				}
				else -> super.handleMessage(message)
			}
		}
	}

	private var messenger: Messenger? = null
	private lateinit var notificationManager: NotificationManager
	private var thread: NativeServerThread? = null
	private var stopping: Boolean = false

	override fun onCreate() {
		super.onCreate()

		val manager: NotificationManager? = getSystemService(NotificationManager::class.java)
		if (manager != null) {
			notificationManager = manager
		}

		createNotificationChannel()

		ServiceCompat.startForeground(
			this,
			NOTIFICATION_ID,
			createRunningNotification(),
			ServiceInfo.FOREGROUND_SERVICE_TYPE_MANIFEST
		)
	}

	override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
		if (intent != null) {
			val action: String? = intent.action
			if (action == INTENT_ACTION_START) {
				val commands: Array<String>? = intent.getStringArrayExtra(INTENT_EXTRA_COMMANDS)
				if (commands != null) {
					val serverThread: NativeServerThread = NativeServerThread(this, commands)
					thread = serverThread
					serverThread.start()
				}
			} else if (action == INTENT_ACTION_EXECUTE) {
				val remoteInput: Bundle? = RemoteInput.getResultsFromIntent(intent)
				if (remoteInput != null) {
					val remoteCommand: CharSequence? = remoteInput.getCharSequence(KEY_EXECUTE_TEXT_REPLY)
					if (remoteCommand != null) {
						executeCommand(remoteCommand.toString())
					}
					if (!stopping) {
						// acknowledge remote input so the inline reply completes
						notificationManager.notify(NOTIFICATION_ID, createRunningNotification())
					}
				} else {
					val commands: Array<String>? = intent.getStringArrayExtra(INTENT_EXTRA_COMMANDS)
					if (commands != null) {
						for (i: Int in commands.indices) {
							executeCommand(commands[i])
						}
					}
				}
			}
		}
		if (thread == null) {
			stopSelf()
		}
		return START_NOT_STICKY
	}

	override fun onDestroy() {
		super.onDestroy()
		executeCommand("shutdown")
		ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_DETACH)
		val serverThread: NativeServerThread? = thread
		if (serverThread != null) {
			try {
				serverThread.join(2500)
				if (serverThread.isAlive) {
					// force stop when the native server ignores shutdown
					System.exit(0)
				}
			} catch (_: InterruptedException) {
			}
			thread = null
		}
	}

	override fun onBind(intent: Intent?): IBinder? {
		val createdMessenger: Messenger = Messenger(IncomingHandler(this))
		messenger = createdMessenger
		return createdMessenger.binder
	}

	override fun onUnbind(intent: Intent?): Boolean {
		// stop the server if the client activity is killed in the background
		executeCommand("shutdown")
		return false
	}

	private fun createNotificationChannel() {
		if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) {
			return
		}
		val channelName: String = getString(R.string.server_name)
		val channelDescription: String = getString(R.string.server_notification_channel_description)
		val channel: NotificationChannel = NotificationChannel(
			NOTIFICATION_CHANNEL_ID,
			channelName,
			NotificationManager.IMPORTANCE_DEFAULT
		)
		channel.description = channelDescription
		notificationManager.createNotificationChannel(channel)
	}

	private fun createRunningNotification(): Notification {
		val activityIntent: Intent = Intent(this, ClientActivity::class.java)
		val activityActionIntent: PendingIntent = PendingIntent.getActivity(
			this,
			0,
			activityIntent,
			PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
		)

		val stopIntent: Intent = Intent(this, ServerService::class.java)
		stopIntent.action = INTENT_ACTION_EXECUTE
		stopIntent.putExtra(INTENT_EXTRA_COMMANDS, arrayOf("shutdown"))

		val stopActionIntent: PendingIntent = PendingIntent.getService(
			this,
			0,
			stopIntent,
			PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
		)

		val stopLabel: String = getString(R.string.server_notification_action_stop)
		val stopAction: NotificationCompat.Action = NotificationCompat.Action.Builder(
			android.R.drawable.ic_menu_view,
			stopLabel,
			stopActionIntent
		)
			.setAuthenticationRequired(true)
			.build()

		val executeCommandIntent: Intent = Intent(this, ServerService::class.java)
		executeCommandIntent.action = INTENT_ACTION_EXECUTE

		val executeCommandActionIntent: PendingIntent = PendingIntent.getService(
			this,
			0,
			executeCommandIntent,
			PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE
		)

		val runCommandLabel: String = getString(R.string.server_notification_action_run_command)
		val remoteInput: RemoteInput = RemoteInput.Builder(KEY_EXECUTE_TEXT_REPLY)
			.setLabel(runCommandLabel)
			.build()

		val executeAction: NotificationCompat.Action = NotificationCompat.Action.Builder(
			android.R.drawable.ic_menu_view,
			runCommandLabel,
			executeCommandActionIntent
		)
			.setAuthenticationRequired(true)
			.addRemoteInput(remoteInput)
			.build()

		val runningTitle: String = getString(R.string.server_notification_description_default)
		return NotificationCompat.Builder(this, NOTIFICATION_CHANNEL_ID)
			.setOngoing(true)
			.setAutoCancel(false)
			.setContentTitle(runningTitle)
			.setSmallIcon(R.mipmap.ic_launcher)
			.setPriority(NotificationCompat.PRIORITY_DEFAULT)
			.setAllowSystemGeneratedContextualActions(false)
			.setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
			.setContentIntent(activityActionIntent)
			.setDeleteIntent(stopActionIntent)
			.addAction(stopAction)
			.addAction(executeAction)
			.build()
	}

	private fun createStoppingNotification(): Notification {
		val stoppingTitle: String = getString(R.string.server_notification_description_stopping)
		return NotificationCompat.Builder(this, NOTIFICATION_CHANNEL_ID)
			.setOngoing(true)
			.setContentTitle(stoppingTitle)
			.setSmallIcon(R.mipmap.ic_launcher)
			.setPriority(NotificationCompat.PRIORITY_DEFAULT)
			.setAllowSystemGeneratedContextualActions(false)
			.build()
	}

	private fun executeCommand(command: String) {
		if (thread == null) {
			return
		}
		if (command.equals("shutdown", ignoreCase = true)) {
			if (stopping) {
				return
			}
			stopping = true
			notificationManager.notify(NOTIFICATION_ID, createStoppingNotification())
		}
		NativeServer.executeCommand(command)
	}

	public companion object {
		private const val NOTIFICATION_CHANNEL_ID: String = "LOCAL_SERVER_CHANNEL_ID"
		private const val NOTIFICATION_ID: Int = 1

		private const val MESSAGE_CODE_EXECUTE_COMMAND: Int = 1
		private const val MESSAGE_EXTRA_COMMAND: String = "command"

		private const val INTENT_ACTION_START: String = "start"
		private const val INTENT_ACTION_EXECUTE: String = "execute"
		private const val INTENT_EXTRA_COMMANDS: String = "commands"
		private const val KEY_EXECUTE_TEXT_REPLY: String = "execute-command-reply"

		init {
			System.loadLibrary("DDNet-Server")
		}

		@JvmStatic
		public fun createStartIntent(context: Context, arguments: Array<String>): Intent {
			val intent: Intent = Intent(context, ServerService::class.java)
			intent.action = INTENT_ACTION_START
			intent.putExtra(INTENT_EXTRA_COMMANDS, arguments)
			return intent
		}

		@JvmStatic
		public fun createExecuteCommandMessage(command: String): Message {
			val message: Message = Message.obtain(null, MESSAGE_CODE_EXECUTE_COMMAND, 0, 0)
			message.data.putString(MESSAGE_EXTRA_COMMAND, command)
			return message
		}
	}
}

private class NativeServerThread(
	context: Context,
	private val arguments: Array<String>
) : Thread() {
	private val applicationContext: Context = context.applicationContext

	override fun run() {
		val workingDirectory: File? = applicationContext.getExternalFilesDir(null)
		if (workingDirectory == null) {
			Handler(applicationContext.mainLooper).post {
				val message: String = applicationContext.getString(R.string.server_error_external_files_inaccessible)
				Toast.makeText(applicationContext, message, Toast.LENGTH_LONG).show()
				terminateProcess()
			}
			return
		}

		val workingDirPath: String = workingDirectory.absolutePath
		val result: Int = NativeServer.runServer(workingDirPath, arguments)
		Handler(applicationContext.mainLooper).post {
			if (result != 0) {
				val message: String = applicationContext.getString(R.string.server_error_exit_code, result)
				Toast.makeText(applicationContext, message, Toast.LENGTH_LONG).show()
			}
			terminateProcess()
		}
	}

	private companion object {
		private fun terminateProcess() {
			// reset native static state cleanly across server restarts
			System.exit(0)
		}
	}
}

internal object NativeServer {
	@JvmStatic
	external fun runServer(workingDirectory: String, arguments: Array<String>): Int

	@JvmStatic
	external fun executeCommand(command: String)
}
