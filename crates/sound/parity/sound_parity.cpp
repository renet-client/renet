// C ABI over the original engine/client/sound.cpp for tests/parity.rs, plus
// encoders that generate Ogg Opus and WavPack test inputs.
//
// The private members of CSound are reached through the explicit-instantiation
// access rule (see ROB below).
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cinttypes>
#include <cmath>
#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <functional>
#include <limits>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <string>
#include <thread>
#include <unordered_map>
#include <vector>

extern "C" {
#include <ogg/ogg.h>
#include <opus.h>
#include <opus_multistream.h>
#include <opusfile.h>
#include <wavpack.h>
}

#include <engine/client/sound.cpp>

// Explicit instantiations may name private members; the friend function then
// hands out the member pointer.
template<typename Tag, typename Tag::type M>
struct Rob
{
	friend typename Tag::type get(Tag) { return M; }
};
#define ROB(Name, Class, Type, Member) \
	struct Name \
	{ \
		using T = Type; \
		typedef T Class::*type; \
		friend type get(Name); \
	}; \
	template struct Rob<Name, &Class::Member>;

ROB(TSamples, CSound, CSample[512], m_aSamples)
ROB(TVoices, CSound, CVoice[256], m_aVoices)
ROB(TChannels, CSound, CChannel[16], m_aChannels)
ROB(TFirstFree, CSound, int, m_FirstFreeSampleIndex)
ROB(TNextVoice, CSound, int, m_NextVoice)
ROB(TMixingRate, CSound, int, m_MixingRate)
ROB(TMaxFrames, CSound, uint32_t, m_MaxFrames)
ROB(TMixBuffer, CSound, int *, m_pMixBuffer)
ROB(TSoundVolume, CSound, std::atomic<int>, m_SoundVolume)
ROB(TSoundEnabled, CSound, bool, m_SoundEnabled)
ROB(TPlaybackTime, CSound, int64_t, m_PlaybackTime)
ROB(THandleId, ISound::CVoiceHandle, int, m_Id)
ROB(THandleAge, ISound::CVoiceHandle, int, m_Age)
struct TAdvancePlayback
{
	typedef void (CSound::*type)();
	friend type get(TAdvancePlayback);
};
template struct Rob<TAdvancePlayback, &CSound::AdvancePlayback>;

#define M(p, Name) ((p)->*get(Name()))

#include <base/dbg.h>
#include <base/log.h>
#include <base/time.h>
#include <engine/shared/config.h>

// ---- stubs for what the compiled upstream files leave undefined ----

CConfig g_Config;

static std::string g_Log;
static int64_t g_Now = 0;

void log_log(LEVEL Level, const char *pSys, const char *pFmt, ...)
{
	char aBuf[1024];
	va_list Args;
	va_start(Args, pFmt);
	vsnprintf(aBuf, sizeof(aBuf), pFmt, Args);
	va_end(Args);
	g_Log += std::to_string((int)Level);
	g_Log += ' ';
	g_Log += pSys;
	g_Log += ": ";
	g_Log += aBuf;
	g_Log += '\n';
}

void dbg_assert_imp(const char *pFilename, int Line, const char *pFmt, ...)
{
	fprintf(stderr, "dbg_assert %s:%d %s\n", pFilename, Line, pFmt);
	abort();
}

int64_t time_get() { return g_Now; }

// ---- engine shim ----

extern "C" {

void *cpp_sound_new(int MixingRate, unsigned MaxFrames, int MasterVolume)
{
	CSound *p = new CSound;
	for(size_t i = 0; i < std::size(M(p, TSamples)) - 1; ++i)
	{
		M(p, TSamples)[i].m_Index = i;
		M(p, TSamples)[i].m_NextFreeSampleIndex = i + 1;
		M(p, TSamples)[i].m_pData = nullptr;
	}
	M(p, TSamples)[std::size(M(p, TSamples)) - 1].m_Index = std::size(M(p, TSamples)) - 1;
	M(p, TSamples)[std::size(M(p, TSamples)) - 1].m_NextFreeSampleIndex = SAMPLE_INDEX_FULL;
	M(p, TFirstFree) = 0;
	M(p, TMixingRate) = MixingRate;
	M(p, TMaxFrames) = MaxFrames;
	M(p, TMixBuffer) = (int *)calloc(MaxFrames * 2, sizeof(int));
	M(p, TSoundVolume) = MasterVolume;
	M(p, TSoundEnabled) = true;
	return p;
}

void cpp_sound_free(void *pS)
{
	CSound *p = (CSound *)pS;
	for(auto &Sample : M(p, TSamples))
		free(Sample.m_pData);
	free(M(p, TMixBuffer));
	delete p;
}

void cpp_sound_set_enabled(void *pS, int Enabled) { M(((CSound *)pS), TSoundEnabled) = Enabled != 0; }
void cpp_sound_set_master(void *pS, int Vol) { M(((CSound *)pS), TSoundVolume) = Vol; }

int cpp_sound_load_mem(void *pS, int Wv, const unsigned char *pData, unsigned Size, int Force, const char *pName)
{
	CSound *p = (CSound *)pS;
	return Wv ? p->LoadWVFromMem(pData, Size, Force != 0, pName) : p->LoadOpusFromMem(pData, Size, Force != 0, pName);
}

void cpp_sound_unload(void *pS, int Id) { ((CSound *)pS)->UnloadSample(Id); }

// out: loaded, num_frames, rate, channels, loop_start, paused_at, index, next_free
void cpp_sound_sample(void *pS, int Id, int *pOut)
{
	const CSample &s = M(((CSound *)pS), TSamples)[Id];
	pOut[0] = s.m_pData != nullptr;
	pOut[1] = s.m_NumFrames;
	pOut[2] = s.m_Rate;
	pOut[3] = s.m_Channels;
	pOut[4] = s.m_LoopStart;
	pOut[5] = s.m_PausedAt;
	pOut[6] = s.m_Index;
	pOut[7] = s.m_NextFreeSampleIndex;
}

size_t cpp_sound_sample_data(void *pS, int Id, short *pBuf, size_t Cap)
{
	const CSample &s = M(((CSound *)pS), TSamples)[Id];
	if(!s.m_pData)
		return 0;
	size_t n = (size_t)s.m_NumFrames * s.m_Channels;
	if(pBuf)
		memcpy(pBuf, s.m_pData, std::min(n, Cap) * sizeof(short));
	return n;
}

// ints: sample index or -1, channel index, age, tick, vol, flags, shape
// floats: pos x, pos y, falloff, radius/width, height
void cpp_sound_voice(void *pS, int Id, int *pI, float *pF)
{
	CSound *p = (CSound *)pS;
	const CVoice &v = M(p, TVoices)[Id];
	pI[0] = v.m_pSample ? (int)(v.m_pSample - M(p, TSamples)) : -1;
	pI[1] = v.m_pChannel ? (int)(v.m_pChannel - M(p, TChannels)) : 0;
	pI[2] = v.m_Age;
	pI[3] = v.m_Tick;
	pI[4] = v.m_Vol;
	pI[5] = v.m_Flags;
	pI[6] = v.m_Shape;
	pF[0] = v.m_Position.x;
	pF[1] = v.m_Position.y;
	pF[2] = v.m_Falloff;
	pF[3] = v.m_Rectangle.m_Width;
	pF[4] = v.m_Rectangle.m_Height;
}

void cpp_sound_indices(void *pS, int *pFirstFree, int *pNextVoice)
{
	CSound *p = (CSound *)pS;
	*pFirstFree = M(p, TFirstFree);
	*pNextVoice = M(p, TNextVoice);
}

void cpp_sound_channel(void *pS, int Id, int *pVol, int *pPan)
{
	CSound *p = (CSound *)pS;
	*pVol = M(p, TChannels)[Id].m_Vol;
	*pPan = M(p, TChannels)[Id].m_Pan;
}

void cpp_sound_set_channel(void *pS, int Id, float Vol, float Pan) { ((CSound *)pS)->SetChannel(Id, Vol, Pan); }
void cpp_sound_set_listener(void *pS, float x, float y) { ((CSound *)pS)->SetListenerPosition(vec2(x, y)); }

// How: 0 = Play(4 args), 1 = PlayAt, 2 = Play(5 args)
void cpp_sound_play(void *pS, int How, int Ch, int Sid, int Flags, float Vol, float x, float y, int *pId, int *pAge)
{
	CSound *p = (CSound *)pS;
	ISound::CVoiceHandle h;
	if(How == 0)
		h = p->Play(Ch, Sid, Flags, Vol);
	else if(How == 1)
		h = p->PlayAt(Ch, Sid, Flags, Vol, vec2(x, y));
	else
		h = p->Play(Ch, Sid, Flags, Vol, vec2(x, y));
	*pId = h.Id();
	*pAge = h.Age();
}

// Op: 0 volume, 1 falloff, 2 position, 3 time offset, 4 circle, 5 rectangle, 6 stop voice
void cpp_sound_voice_op(void *pS, int Op, int Id, int Age, float a, float b)
{
	CSound *p = (CSound *)pS;
	ISound::CVoiceHandle h;
	h.*get(THandleId()) = Id;
	h.*get(THandleAge()) = Age;
	switch(Op)
	{
	case 0: p->SetVoiceVolume(h, a); break;
	case 1: p->SetVoiceFalloff(h, a); break;
	case 2: p->SetVoicePosition(h, vec2(a, b)); break;
	case 3: p->SetVoiceTimeOffset(h, a); break;
	case 4: p->SetVoiceCircle(h, a); break;
	case 5: p->SetVoiceRectangle(h, a, b); break;
	case 6: p->StopVoice(h); break;
	}
}

// Op: 0 pause, 1 stop, 2 stop all, 3 is playing, 4 total time, 5 current time, 6 set current time
float cpp_sound_sample_op(void *pS, int Op, int Sid, float t)
{
	CSound *p = (CSound *)pS;
	switch(Op)
	{
	case 0: p->Pause(Sid); return 0;
	case 1: p->Stop(Sid); return 0;
	case 2: p->StopAll(); return 0;
	case 3: return p->IsPlaying(Sid) ? 1.0f : 0.0f;
	case 4: return p->GetSampleTotalTime(Sid);
	case 5: return p->GetSampleCurrentTime(Sid);
	case 6: p->SetSampleCurrentTime(Sid, t); return 0;
	}
	return 0;
}

void cpp_sound_mix(void *pS, short *pOut, unsigned Frames) { ((CSound *)pS)->Mix(pOut, Frames); }

void cpp_sound_advance_playback(void *pS, int64_t Now)
{
	g_Now = Now;
	(((CSound *)pS)->*get(TAdvancePlayback()))();
}

int64_t cpp_sound_playback_time(void *pS) { return M(((CSound *)pS), TPlaybackTime); }

size_t cpp_sound_take_log(char *pBuf, size_t Cap)
{
	size_t n = std::min(Cap, g_Log.size());
	memcpy(pBuf, g_Log.data(), n);
	g_Log.erase(0, n);
	return n;
}

// ---- test input generators ----

static uint32_t Next(uint32_t &s)
{
	s ^= s << 13;
	s ^= s >> 17;
	s ^= s << 5;
	return s;
}

static void FillPcm(std::vector<float> &v, int Channels, int Frames, uint32_t Seed)
{
	v.resize((size_t)Frames * Channels);
	uint32_t s = Seed | 1;
	float f1 = 100.0f + (Next(s) % 2000), f2 = 50.0f + (Next(s) % 5000);
	float amp = 0.05f + (Next(s) % 100) / 100.0f;
	for(int i = 0; i < Frames; i++)
		for(int c = 0; c < Channels; c++)
		{
			float noise = ((int)(Next(s) % 2001) - 1000) / 8000.0f;
			v[(size_t)i * Channels + c] = amp * (std::sin(i * f1 * 6.2831853f / 48000.0f + c) * 0.7f + std::sin(i * f2 * 6.2831853f / 48000.0f) * 0.3f) + noise * amp;
		}
}

static void Put16(std::vector<unsigned char> &v, int x)
{
	v.push_back(x & 255);
	v.push_back((x >> 8) & 255);
}
static void Put32(std::vector<unsigned char> &v, uint32_t x)
{
	for(int i = 0; i < 4; i++)
		v.push_back((x >> (8 * i)) & 255);
}

static void PageOut(ogg_stream_state *os, std::vector<unsigned char> &Out, bool Flush)
{
	ogg_page og;
	while(Flush ? ogg_stream_flush(os, &og) : ogg_stream_pageout(os, &og))
	{
		Out.insert(Out.end(), og.header, og.header + og.header_len);
		Out.insert(Out.end(), og.body, og.body + og.body_len);
	}
}

// Ogg Opus with the given comments (separated by '\n'). Returns a malloc'd buffer.
unsigned char *cpp_gen_opus(int Channels, int Frames, int Gain, const char *pComments, uint32_t Seed, size_t *pSize)
{
	int Err = 0;
	int Streams = 1, Coupled = Channels == 2 ? 1 : 0;
	unsigned char aMapping[8] = {0, 1, 2, 3, 4, 5, 6, 7};
	OpusMSEncoder *pEnc = nullptr;
	OpusEncoder *pSimple = nullptr;
	if(Channels > 2)
		pEnc = opus_multistream_surround_encoder_create(48000, Channels, 1, &Streams, &Coupled, aMapping, OPUS_APPLICATION_AUDIO, &Err);
	else
		pSimple = opus_encoder_create(48000, Channels, OPUS_APPLICATION_AUDIO, &Err);
	if(Err != OPUS_OK)
		return nullptr;
	opus_int32 Lookahead = 0;
	if(pEnc)
		opus_multistream_encoder_ctl(pEnc, OPUS_GET_LOOKAHEAD(&Lookahead));
	else
		opus_encoder_ctl(pSimple, OPUS_GET_LOOKAHEAD(&Lookahead));

	std::vector<unsigned char> Out, Head, Tags;
	ogg_stream_state os;
	ogg_stream_init(&os, (int)(Seed & 0x7fffffff));

	Head.insert(Head.end(), {'O', 'p', 'u', 's', 'H', 'e', 'a', 'd', 1, (unsigned char)Channels});
	Put16(Head, Lookahead);
	Put32(Head, 48000);
	Put16(Head, Gain);
	Head.push_back(Channels > 2 ? 1 : 0);
	if(Channels > 2)
	{
		Head.push_back(Streams);
		Head.push_back(Coupled);
		Head.insert(Head.end(), aMapping, aMapping + Channels);
	}
	ogg_packet op = {};
	op.packet = Head.data();
	op.bytes = Head.size();
	op.b_o_s = 1;
	ogg_stream_packetin(&os, &op);
	PageOut(&os, Out, true);

	Tags.insert(Tags.end(), {'O', 'p', 'u', 's', 'T', 'a', 'g', 's'});
	Put32(Tags, 5);
	Tags.insert(Tags.end(), {'r', 'e', 'n', 'e', 't'});
	std::vector<std::string> vComments;
	if(pComments && *pComments)
	{
		std::string c = pComments, cur;
		for(char ch : c)
		{
			if(ch == '\n')
			{
				vComments.push_back(cur);
				cur.clear();
			}
			else
				cur += ch;
		}
		vComments.push_back(cur);
	}
	Put32(Tags, vComments.size());
	for(auto &c : vComments)
	{
		Put32(Tags, c.size());
		Tags.insert(Tags.end(), c.begin(), c.end());
	}
	op = {};
	op.packet = Tags.data();
	op.bytes = Tags.size();
	op.packetno = 1;
	ogg_stream_packetin(&os, &op);
	PageOut(&os, Out, true);

	const int FrameSize = 960;
	int Total = Frames + Lookahead;
	std::vector<float> Pcm;
	FillPcm(Pcm, Channels, Total + FrameSize, Seed);
	std::vector<float> Padded = Pcm;
	for(size_t i = (size_t)Frames * Channels; i < Padded.size(); i++)
		Padded[i] = 0; // silence after the end
	unsigned char aPacket[4000];
	int64_t Granule = 0;
	int64_t PacketNo = 2;
	int Encoded = 0;
	do
	{
		int n = pEnc ? opus_multistream_encode_float(pEnc, &Padded[(size_t)Encoded * Channels], FrameSize, aPacket, sizeof(aPacket)) :
			       opus_encode_float(pSimple, &Padded[(size_t)Encoded * Channels], FrameSize, aPacket, sizeof(aPacket));
		if(n < 0)
			break;
		Encoded += FrameSize;
		Granule = Encoded;
		bool Last = Encoded >= Total;
		op = {};
		op.packet = aPacket;
		op.bytes = n;
		op.e_o_s = Last;
		op.granulepos = Last ? (int64_t)Lookahead + Frames : Granule;
		op.packetno = PacketNo++;
		ogg_stream_packetin(&os, &op);
		PageOut(&os, Out, Last);
		if(Last)
			break;
	} while(true);
	ogg_stream_clear(&os);
	if(pEnc)
		opus_multistream_encoder_destroy(pEnc);
	if(pSimple)
		opus_encoder_destroy(pSimple);

	unsigned char *pRes = (unsigned char *)malloc(Out.size());
	memcpy(pRes, Out.data(), Out.size());
	*pSize = Out.size();
	return pRes;
}

static int BlockOut(void *pId, void *pData, int32_t Bcount)
{
	auto *pV = (std::vector<unsigned char> *)pId;
	pV->insert(pV->end(), (unsigned char *)pData, (unsigned char *)pData + Bcount);
	return 1;
}

// WavPack. Mode: 0 lossless, 1 hybrid lossy, 2 float, 3 unknown length.
unsigned char *cpp_gen_wv(int Channels, int Bits, int Rate, int Frames, int Mode, uint32_t Seed, size_t *pSize)
{
	std::vector<unsigned char> Out;
	WavpackContext *pWpc = WavpackOpenFileOutput(BlockOut, &Out, nullptr);
	WavpackConfig Cfg = {};
	Cfg.bytes_per_sample = (Bits + 7) / 8;
	Cfg.bits_per_sample = Bits;
	Cfg.num_channels = Channels;
	Cfg.channel_mask = Channels == 1 ? 4 : (1 << Channels) - 1;
	Cfg.sample_rate = Rate;
	if(Mode == 1)
	{
		Cfg.flags |= CONFIG_HYBRID_FLAG;
		Cfg.bitrate = 3.0f;
	}
	if(Mode == 2)
		Cfg.float_norm_exp = 127;
	if(!WavpackSetConfiguration64(pWpc, &Cfg, Mode == 3 ? -1 : Frames, nullptr) || !WavpackPackInit(pWpc))
	{
		WavpackCloseFile(pWpc);
		return nullptr;
	}
	std::vector<float> Pcm;
	FillPcm(Pcm, Channels, Frames, Seed);
	std::vector<int32_t> Ints(Pcm.size());
	for(size_t i = 0; i < Pcm.size(); i++)
	{
		if(Mode == 2)
		{
			float f = Pcm[i];
			memcpy(&Ints[i], &f, 4);
		}
		else
			Ints[i] = (int32_t)std::lround(Pcm[i] * ((1 << (Bits - 1)) - 1));
	}
	WavpackPackSamples(pWpc, Ints.data(), Frames);
	WavpackFlushSamples(pWpc);
	WavpackCloseFile(pWpc);
	unsigned char *pRes = (unsigned char *)malloc(Out.size());
	memcpy(pRes, Out.data(), Out.size());
	*pSize = Out.size();
	return pRes;
}

void cpp_gen_free(unsigned char *p) { free(p); }
}
