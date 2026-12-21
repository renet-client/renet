#ifndef RENET_PARITY_SDL_AUDIO_H
#define RENET_PARITY_SDL_AUDIO_H
#include <cstdint>
#define SDLCALL
typedef uint8_t Uint8;
typedef uint16_t Uint16;
typedef uint32_t Uint32;
typedef uint16_t SDL_AudioFormat;
typedef uint32_t SDL_AudioDeviceID;
typedef void(SDLCALL *SDL_AudioCallback)(void *userdata, Uint8 *stream, int len);
typedef struct SDL_AudioSpec
{
	int freq;
	SDL_AudioFormat format;
	Uint8 channels;
	Uint8 silence;
	Uint16 samples;
	Uint16 padding;
	Uint32 size;
	SDL_AudioCallback callback;
	void *userdata;
} SDL_AudioSpec;
#define AUDIO_S16 0x8010
#define SDL_INIT_AUDIO 0x00000010u
#define SDL_AUDIO_ALLOW_FREQUENCY_CHANGE 0x00000001
typedef enum
{
	SDL_AUDIO_STOPPED = 0,
	SDL_AUDIO_PLAYING,
	SDL_AUDIO_PAUSED
} SDL_AudioStatus;
static inline int SDL_InitSubSystem(Uint32) { return 0; }
static inline void SDL_QuitSubSystem(Uint32) {}
static inline const char *SDL_GetError() { return "stub"; }
static inline const char *SDL_GetCurrentAudioDriver() { return "stub"; }
static inline SDL_AudioDeviceID SDL_OpenAudioDevice(const char *, int, const SDL_AudioSpec *, SDL_AudioSpec *, int) { return 0; }
static inline void SDL_PauseAudioDevice(SDL_AudioDeviceID, int) {}
static inline void SDL_CloseAudioDevice(SDL_AudioDeviceID) {}
static inline SDL_AudioStatus SDL_GetAudioDeviceStatus(SDL_AudioDeviceID) { return SDL_AUDIO_STOPPED; }
static inline int SDL_GetNumAudioDevices(int) { return 0; }
#endif
