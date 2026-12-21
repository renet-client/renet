#include <android/android_main.h>

#include <SDL.h>
#include <jni.h>

#include <algorithm>
#include <cstddef>
#include <cstring>

static void CopyJString(JNIEnv *pEnv, jstring Str, char *pOut, int Cap)
{
	if(!pOut || Cap <= 0)
	{
		return;
	}
	pOut[0] = '\0';
	if(!Str)
	{
		return;
	}
	const char *pUtf = pEnv->GetStringUTFChars(Str, nullptr);
	if(pUtf)
	{
		const size_t Len = std::min(std::strlen(pUtf), static_cast<size_t>(Cap - 1));
		std::memcpy(pOut, pUtf, Len);
		pOut[Len] = '\0';
		pEnv->ReleaseStringUTFChars(Str, pUtf);
	}
}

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

void renet_android_import_assets(const char *p_asset_dir, bool is_audio)
{
	JNIEnv *pEnv = static_cast<JNIEnv *>(SDL_AndroidGetJNIEnv());
	jobject Activity = static_cast<jobject>(SDL_AndroidGetActivity());
	jclass ActivityClass = pEnv->GetObjectClass(Activity);
	jstring AssetDir = pEnv->NewStringUTF(p_asset_dir);
	jmethodID MethodId = pEnv->GetMethodID(ActivityClass, "importAssets", "(Ljava/lang/String;Z)V");
	pEnv->CallVoidMethod(Activity, MethodId, AssetDir, static_cast<jboolean>(is_audio));
	pEnv->DeleteLocalRef(AssetDir);
	pEnv->DeleteLocalRef(Activity);
	pEnv->DeleteLocalRef(ActivityClass);
}

void renet_android_export_asset(const char *p_source_path, const char *p_display_name, bool is_dir)
{
	JNIEnv *pEnv = static_cast<JNIEnv *>(SDL_AndroidGetJNIEnv());
	jobject Activity = static_cast<jobject>(SDL_AndroidGetActivity());
	jclass ActivityClass = pEnv->GetObjectClass(Activity);
	jstring SourcePath = pEnv->NewStringUTF(p_source_path);
	jstring DisplayName = pEnv->NewStringUTF(p_display_name);
	jmethodID MethodId = pEnv->GetMethodID(ActivityClass, "exportAsset", "(Ljava/lang/String;Ljava/lang/String;Z)V");
	pEnv->CallVoidMethod(Activity, MethodId, SourcePath, DisplayName, static_cast<jboolean>(is_dir));
	pEnv->DeleteLocalRef(SourcePath);
	pEnv->DeleteLocalRef(DisplayName);
	pEnv->DeleteLocalRef(Activity);
	pEnv->DeleteLocalRef(ActivityClass);
}

void renet_android_poll_import_status(
	bool *p_importing,
	bool *p_finished,
	int *p_permille,
	char *p_label,
	int label_cap,
	char *p_error,
	int error_cap)
{
	JNIEnv *pEnv = static_cast<JNIEnv *>(SDL_AndroidGetJNIEnv());
	jobject Activity = static_cast<jobject>(SDL_AndroidGetActivity());
	jclass ActivityClass = pEnv->GetObjectClass(Activity);

	jmethodID MidImporting = pEnv->GetMethodID(ActivityClass, "isImportingAssets", "()Z");
	jmethodID MidFinished = pEnv->GetMethodID(ActivityClass, "takeAssetsImported", "()Z");
	jmethodID MidPermille = pEnv->GetMethodID(ActivityClass, "getImportProgressPermille", "()I");
	jmethodID MidLabel = pEnv->GetMethodID(ActivityClass, "getImportLabel", "()Ljava/lang/String;");
	jmethodID MidError = pEnv->GetMethodID(ActivityClass, "takeImportError", "()Ljava/lang/String;");

	const bool Importing = pEnv->CallBooleanMethod(Activity, MidImporting);
	const bool Finished = pEnv->CallBooleanMethod(Activity, MidFinished);
	const int Permille = pEnv->CallIntMethod(Activity, MidPermille);
	jstring Label = static_cast<jstring>(pEnv->CallObjectMethod(Activity, MidLabel));
	jstring Error = static_cast<jstring>(pEnv->CallObjectMethod(Activity, MidError));

	if(p_importing)
		*p_importing = Importing;
	if(p_finished)
		*p_finished = Finished;
	if(p_permille)
		*p_permille = Permille;
	CopyJString(pEnv, Label, p_label, label_cap);
	CopyJString(pEnv, Error, p_error, error_cap);

	if(Label)
		pEnv->DeleteLocalRef(Label);
	if(Error)
		pEnv->DeleteLocalRef(Error);
	pEnv->DeleteLocalRef(Activity);
	pEnv->DeleteLocalRef(ActivityClass);
}

}
