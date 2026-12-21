#include <android/android_main.h>

#include <cstddef>

extern "C" {

const char *renet_android_init()
{
	return InitAndroid();
}

void renet_android_restart_app()
{
	RestartAndroidApp();
}

bool renet_android_start_server(const char **pp_arguments, size_t num_arguments)
{
	return StartAndroidServer(pp_arguments, num_arguments);
}

void renet_android_execute_server_command(const char *p_command)
{
	ExecuteAndroidServerCommand(p_command);
}

bool renet_android_is_server_running()
{
	return IsAndroidServerRunning();
}

}
