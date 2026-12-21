#ifndef RENET_PARITY_SDL_EVENTS_H
#define RENET_PARITY_SDL_EVENTS_H
#include "SDL_audio.h"
#define SDL_AUDIODEVICEADDED 0x1100
#define SDL_AUDIODEVICEREMOVED 0x1101
typedef struct SDL_AudioDeviceEvent
{
	Uint32 type;
	Uint32 timestamp;
	Uint32 which;
	Uint8 iscapture;
} SDL_AudioDeviceEvent;
typedef union SDL_Event
{
	Uint32 type;
	SDL_AudioDeviceEvent adevice;
	Uint8 padding[56];
} SDL_Event;
typedef int(SDLCALL *SDL_EventFilter)(void *userdata, SDL_Event *event);
static inline void SDL_AddEventWatch(SDL_EventFilter, void *) {}
static inline void SDL_DelEventWatch(SDL_EventFilter, void *) {}
#endif
