// Prints every MACRO_CONFIG_* entry of config_variables.h with its values
// evaluated by the compiler, for one platform variant (see gen_config.py).
#include <engine/shared/config.h>

#include <cstdio>

#undef CONF_FAMILY_UNIX
#undef CONF_FAMILY_WINDOWS
#undef CONF_PLATFORM_LINUX
#undef CONF_PLATFORM_MACOS
#undef CONF_PLATFORM_ANDROID
#undef CONF_PLATFORM_IOS
#undef CONF_PLATFORM_EMSCRIPTEN
#undef CONF_ARCH_IA32
#undef CONF_ARCH_AMD64
#undef CONF_ARCH_ARM64
#undef CONF_DEBUG
#undef CONF_WEBSOCKETS
#undef CONF_UPNP
#undef CFGFLAG_DEBUG_SERVER
#undef CFGFLAG_DEBUG_CLIENT
#define CFGFLAG_DEBUG_SERVER 0
#define CFGFLAG_DEBUG_CLIENT 0

#if defined(V_LINUX)
#define CONF_FAMILY_UNIX 1
#define CONF_PLATFORM_LINUX 1
#elif defined(V_WINDOWS)
#define CONF_FAMILY_WINDOWS 1
#elif defined(V_MACOS)
#define CONF_FAMILY_UNIX 1
#define CONF_PLATFORM_MACOS 1
#elif defined(V_ANDROID)
#define CONF_FAMILY_UNIX 1
#define CONF_PLATFORM_ANDROID 1
#elif defined(V_IOS)
#define CONF_FAMILY_UNIX 1
#define CONF_PLATFORM_IOS 1
#endif
#if defined(V_X86)
#define CONF_ARCH_IA32 1
#endif

static void PrintStr(const char *p)
{
	putchar('"');
	for(; *p; p++)
	{
		unsigned char c = *p;
		if(c == '"' || c == '\\')
			printf("\\%c", c);
		else if(c < 0x20 || c >= 0x7f)
			printf("\\x%02x", c);
		else
			putchar(c);
	}
	putchar('"');
}

int main()
{
#define MACRO_CONFIG_INT(Name, ScriptName, Def, Min, Max, Flags, Desc) \
	printf("INT\t%s\t%s\t%d\t%d\t%d\t%d\t", #Name, #ScriptName, (int)(Def), (int)(Min), (int)(Max), (int)(Flags)); \
	PrintStr(Desc); \
	printf("\n");
#define MACRO_CONFIG_COL(Name, ScriptName, Def, Flags, Desc) \
	printf("COL\t%s\t%s\t%u\t0\t0\t%d\t", #Name, #ScriptName, (unsigned)(Def), (int)(Flags)); \
	PrintStr(Desc); \
	printf("\n");
#define MACRO_CONFIG_STR(Name, ScriptName, Len, Def, Flags, Desc) \
	printf("STR\t%s\t%s\t", #Name, #ScriptName); \
	PrintStr(Def); \
	printf("\t%d\t0\t%d\t", (int)(Len), (int)(Flags)); \
	PrintStr(Desc); \
	printf("\n");
#include <engine/shared/config_variables.h>
	return 0;
}
