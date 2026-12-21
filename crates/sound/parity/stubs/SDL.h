// Minimal stand-in for SDL2 so that the original engine/client/sound.cpp
// compiles in the differential tests. No device is ever opened.
#ifndef RENET_PARITY_SDL_H
#define RENET_PARITY_SDL_H
#include "SDL_audio.h"
#include "SDL_events.h"
#endif
