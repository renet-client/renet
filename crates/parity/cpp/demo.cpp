// Parity shim for the `demo` module (crates/parity/tests/demo.rs).
//
// engine/shared/demo.cpp is #included here (not listed in demo.list) with
// time_get / set_new_tick / str_timestamp redirected to a fake clock and a
// fixed timestamp, so recording and playback are deterministic.
// engine/client/ghost.cpp is compiled from demo.list; its header is read
// with private members made public so the storage can be set without a kernel.

#include <base/bytes.h>
#include <base/dbg.h>
#include <base/fs.h>
#include <base/hash.h>
#include <base/io.h>
#include <base/log.h>
#include <base/mem.h>
#include <base/str.h>
#include <base/time.h>

#include <engine/demo.h>
#include <engine/ghost.h>
#include <engine/kernel.h>
#include <engine/shared/compression.h>
#include <engine/shared/config.h>
#include <engine/shared/network.h>
#include <engine/shared/protocol.h>
#include <engine/shared/snapshot.h>
#include <engine/storage.h>

#include <algorithm>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <functional>
#include <optional>
#include <string>
#include <vector>

__attribute__((weak)) CConfig g_Config;
__attribute__((weak)) void dbg_msg(const char *, const char *, ...) {}
__attribute__((weak)) void log_log(LEVEL, const char *, const char *, ...) {}
__attribute__((weak)) void log_log_v(LEVEL, const char *, const char *, va_list) {}
__attribute__((weak)) void log_log_color(LEVEL, LOG_COLOR, const char *, const char *, ...) {}
__attribute__((weak)) void log_log_color_v(LEVEL, LOG_COLOR, const char *, const char *, va_list) {}

static int64_t gs_DemoNow = 0;
static char gs_aDemoTimestamp[64] = "2026-01-02_03-04-05";
static int gs_NumSetNewTick = 0;

static int64_t cpp_demo_time_get_hook() { return gs_DemoNow; }
static void cpp_demo_set_new_tick_hook() { gs_NumSetNewTick++; }
static void cpp_demo_str_timestamp_hook(char *pBuffer, int BufferSize) { str_copy(pBuffer, gs_aDemoTimestamp, BufferSize); }

#define private public
#define class struct
#include <engine/client/ghost.h>
#include <engine/shared/demo.h>
#undef class
#undef private

#define time_get cpp_demo_time_get_hook
#define set_new_tick cpp_demo_set_new_tick_hook
#define str_timestamp cpp_demo_str_timestamp_hook
#include <engine/shared/demo.cpp>
#undef time_get
#undef set_new_tick
#undef str_timestamp

// ---------------------------------------------------------------------------
// Storage rooted in one directory (like renet_demo::DirStorage).

static char gs_aRoot[IO_MAX_PATH_LENGTH] = ".";

static std::string ShimPath(const char *pFilename, int Type)
{
	if(Type == IStorage::TYPE_ABSOLUTE || pFilename[0] == '/')
		return pFilename;
	return std::string(gs_aRoot) + "/" + pFilename;
}

static bool FindIn(const std::filesystem::path &Dir, const std::string &Rel, const char *pFilename, std::string &Out)
{
	std::error_code Ec;
	std::vector<std::filesystem::directory_entry> vEntries;
	for(const auto &E : std::filesystem::directory_iterator(Dir, Ec))
		vEntries.push_back(E);
	if(Ec)
		return false;
	std::sort(vEntries.begin(), vEntries.end(), [](const auto &A, const auto &B) { return A.path().filename().string() < B.path().filename().string(); });
	for(const auto &E : vEntries)
		if(E.path().filename().string() == pFilename && E.is_regular_file())
		{
			Out = Rel + "/" + pFilename;
			return true;
		}
	for(const auto &E : vEntries)
		if(E.is_directory() && FindIn(E.path(), Rel + "/" + E.path().filename().string(), pFilename, Out))
			return true;
	return false;
}

class CDemoShimStorage : public IStorage
{
public:
	int NumPaths() const override { return 0; }
	void ListDirectory(int, const char *, FS_LISTDIR_CALLBACK, void *) override {}
	void ListDirectoryInfo(int, const char *, FS_LISTDIR_CALLBACK_FILEINFO, void *) override {}
	IOHANDLE OpenFile(const char *pFilename, int Flags, int Type, char *pBuffer = nullptr, int BufferSize = 0) override
	{
		std::string Path = ShimPath(pFilename, Type);
		if(pBuffer && BufferSize > 0)
			str_copy(pBuffer, Path.c_str(), BufferSize);
		if(Flags & IOFLAG_READ)
		{
			std::error_code Ec;
			if(!std::filesystem::is_regular_file(Path, Ec))
				return nullptr;
		}
		return io_open(Path.c_str(), Flags);
	}
	bool FileExists(const char *, int) override { return false; }
	bool FolderExists(const char *, int) override { return false; }
	bool ReadFile(const char *, int, void **, unsigned *) override { return false; }
	char *ReadFileStr(const char *, int) override { return nullptr; }
	bool RetrieveTimes(const char *, int, time_t *, time_t *) override { return false; }
	bool CalculateHashes(const char *, int, SHA256_DIGEST *, unsigned *) override { return false; }
	bool FindFile(const char *pFilename, const char *pPath, int Type, char *pBuffer, int BufferSize) override
	{
		std::string Out;
		if(!FindIn(ShimPath(pPath, Type), pPath, pFilename, Out))
			return false;
		str_copy(pBuffer, Out.c_str(), BufferSize);
		return true;
	}
	size_t FindFiles(const char *, const char *, int, std::set<std::string> *) override { return 0; }
	bool RemoveFile(const char *pFilename, int Type) override { return fs_remove(ShimPath(pFilename, Type).c_str()) == 0; }
	bool RemoveFolder(const char *, int) override { return false; }
	bool RenameFile(const char *pOld, const char *pNew, int Type) override { return fs_rename(ShimPath(pOld, Type).c_str(), ShimPath(pNew, Type).c_str()) == 0; }
	bool CreateFolder(const char *, int) override { return false; }
	void GetCompletePath(int, const char *, char *pBuffer, unsigned BufferSize) override { str_copy(pBuffer, "", BufferSize); }
	bool RemoveBinaryFile(const char *) override { return false; }
	bool RenameBinaryFile(const char *, const char *) override { return false; }
	const char *GetBinaryPath(const char *pFilename, char *pBuffer, unsigned BufferSize) override
	{
		str_copy(pBuffer, pFilename, BufferSize);
		return pBuffer;
	}
	const char *GetBinaryPathAbsolute(const char *pFilename, char *pBuffer, unsigned BufferSize) override
	{
		str_copy(pBuffer, pFilename, BufferSize);
		return pBuffer;
	}
};

static CDemoShimStorage gs_DemoStorage;
static CSnapshotDelta gs_aDemoDelta[2];

// The test's message filter: drops messages whose first byte is a multiple of 3.
static bool DemoShimFilter(const void *pData, int DataSize, void *pUser)
{
	return DataSize > 0 && ((const unsigned char *)pData)[0] % 3 == 0;
}

// ---------------------------------------------------------------------------
// Player event log, shared format with the Rust test:
// snapshot/message: [kind u8][cur i32][prev i32][size i32][bytes]
// intra times:      [3][cur i32][prev i32][intra f32][since f32][ticktime f32][current_time i64]

static std::vector<unsigned char> gs_vDemoEvents;

static void PushBytes(const void *p, size_t n)
{
	const unsigned char *b = (const unsigned char *)p;
	gs_vDemoEvents.insert(gs_vDemoEvents.end(), b, b + n);
}

class CDemoShimListener : public CDemoPlayer::IListener
{
public:
	CDemoPlayer *m_pPlayer = nullptr;
	void Push(unsigned char Kind, const void *pData, int Size)
	{
		PushBytes(&Kind, 1);
		PushBytes(&m_pPlayer->m_Info.m_Info.m_CurrentTick, 4);
		PushBytes(&m_pPlayer->m_Info.m_PreviousTick, 4);
		PushBytes(&Size, 4);
		PushBytes(pData, Size);
	}
	void OnDemoPlayerSnapshot(void *pData, int Size) override { Push(1, pData, Size); }
	void OnDemoPlayerMessage(void *pData, int Size) override { Push(2, pData, Size); }
};

struct SDemoShimPlayer
{
	CDemoPlayer *m_pPlayer;
	CDemoShimListener m_Listener;
};

struct SDemoInfoOut
{
	int64_t m_LastUpdate;
	int64_t m_LastScan;
	int64_t m_CurrentTime;
	int32_t m_Paused;
	int32_t m_LiveDemo;
	int32_t m_LivePlayback;
	float m_Speed;
	int32_t m_FirstTick;
	int32_t m_CurrentTick;
	int32_t m_LastTick;
	int32_t m_NumTimelineMarkers;
	int32_t m_aTimelineMarkers[MAX_TIMELINE_MARKERS];
	int32_t m_NextTick;
	int32_t m_PreviousTick;
	float m_IntraTick;
	float m_IntraTickSincePrev;
	float m_TickTime;
	int32_t m_LiveStateUpdating;
	int32_t m_LiveStateFailedCount;
	int32_t m_LiveStateUnchangedCount;
	int32_t m_IsPlaying;
	int32_t m_Sixup;
	int32_t m_SpeedIndex;
	unsigned char m_aHeader[sizeof(CDemoHeader)];
	unsigned char m_aMarkers[sizeof(CTimelineMarkers)];
};

extern "C" {

void cpp_demo_init(const char *pRoot)
{
	CNetBase::Init();
	str_copy(gs_aRoot, pRoot);
	gs_aDemoDelta[0] = CSnapshotDelta();
	gs_aDemoDelta[1] = CSnapshotDelta();
}

void cpp_demo_set_time(int64_t Now) { gs_DemoNow = Now; }
void cpp_demo_set_timestamp(const char *pTimestamp) { str_copy(gs_aDemoTimestamp, pTimestamp); }
int cpp_demo_num_set_new_tick() { return gs_NumSetNewTick; }
void cpp_demo_delta_set_staticsize(int Sixup, int Type, int Size) { gs_aDemoDelta[Sixup ? 1 : 0].SetStaticsize(Type, Size); }
uint64_t cpp_demo_delta_data_rate(int Sixup, int Type) { return gs_aDemoDelta[Sixup ? 1 : 0].GetDataRate(Type); }
uint64_t cpp_demo_delta_data_updates(int Sixup, int Type) { return gs_aDemoDelta[Sixup ? 1 : 0].GetDataUpdates(Type); }

// Builds a snapshot with CSnapshotBuilder; items are (type, id, size_ints, data...) records.
int cpp_demo_build_snapshot(const int *pItems, int NumInts, unsigned char *pOut)
{
	CSnapshotBuilder Builder;
	Builder.Init();
	int i = 0;
	while(i + 3 <= NumInts)
	{
		int Type = pItems[i], Id = pItems[i + 1], Size = pItems[i + 2];
		Builder.NewItem(Type, Id, &pItems[i + 3], Size * sizeof(int));
		i += 3 + Size;
	}
	CSnapshotBuffer Buf;
	int Size = Builder.Finish(&Buf);
	mem_copy(pOut, &Buf, Size);
	return Size;
}

// --- recorder ---------------------------------------------------------------

void *cpp_demo_rec_new(int Sixup, int NoMapData)
{
	CDemoRecorder *p = new CDemoRecorder(&gs_aDemoDelta[Sixup ? 1 : 0], NoMapData != 0);
	mem_zero(&p->m_LastSnapshotData, sizeof(p->m_LastSnapshotData));
	return p;
}
void cpp_demo_rec_free(void *p) { delete(CDemoRecorder *)p; }

// MapMode: 0 = data, 1 = file (path relative to root), 2 = search
int cpp_demo_rec_start(void *p, const char *pFilename, const char *pNetversion, const char *pMap, const unsigned char *pSha, unsigned Crc, const char *pType, unsigned MapSize, const unsigned char *pMapData, int MapMode, const char *pMapFile, int Filter)
{
	SHA256_DIGEST Sha;
	mem_copy(Sha.data, pSha, sizeof(Sha.data));
	IOHANDLE MapFile = nullptr;
	if(MapMode == 1)
	{
		MapFile = io_open(ShimPath(pMapFile, IStorage::TYPE_SAVE).c_str(), IOFLAG_READ);
		if(!MapFile)
			return -2;
	}
	int r = ((CDemoRecorder *)p)->Start(&gs_DemoStorage, pFilename, pNetversion, pMap, Sha, Crc, pType, MapSize, MapMode == 0 ? (unsigned char *)pMapData : nullptr, MapFile, Filter ? DemoShimFilter : nullptr, nullptr);
	if(MapFile)
		io_close(MapFile);
	return r;
}
void cpp_demo_rec_snapshot(void *p, int Tick, const void *pData, int Size) { ((CDemoRecorder *)p)->RecordSnapshot(Tick, pData, Size); }
void cpp_demo_rec_message(void *p, const void *pData, int Size) { ((CDemoRecorder *)p)->RecordMessage(pData, Size); }
void cpp_demo_rec_marker(void *p, int Tick)
{
	if(Tick < 0)
		((CDemoRecorder *)p)->AddDemoMarker();
	else
		((CDemoRecorder *)p)->AddDemoMarker(Tick);
}
int cpp_demo_rec_stop(void *p, int Remove, const char *pTarget) { return ((CDemoRecorder *)p)->Stop(Remove ? IDemoRecorder::EStopMode::REMOVE_FILE : IDemoRecorder::EStopMode::KEEP_FILE, pTarget); }
int cpp_demo_rec_length(void *p) { return ((CDemoRecorder *)p)->Length(); }
int cpp_demo_rec_is_recording(void *p) { return ((CDemoRecorder *)p)->IsRecording(); }
int cpp_demo_rec_has_markers(void *p) { return ((CDemoRecorder *)p)->HasMarkers(); }

// --- player -----------------------------------------------------------------

void *cpp_demo_player_new(int Listener, int IntraFunc)
{
	SDemoShimPlayer *s = new SDemoShimPlayer;
	if(IntraFunc)
	{
		s->m_pPlayer = new CDemoPlayer(&gs_aDemoDelta[0], &gs_aDemoDelta[1], false, [s]() {
			const CDemoPlayer::CPlaybackInfo *pInfo = &s->m_pPlayer->m_Info;
			unsigned char Kind = 3;
			PushBytes(&Kind, 1);
			PushBytes(&pInfo->m_Info.m_CurrentTick, 4);
			PushBytes(&pInfo->m_PreviousTick, 4);
			PushBytes(&pInfo->m_IntraTick, 4);
			PushBytes(&pInfo->m_IntraTickSincePrev, 4);
			PushBytes(&pInfo->m_TickTime, 4);
			PushBytes(&pInfo->m_CurrentTime, 8);
		});
	}
	else
	{
		s->m_pPlayer = new CDemoPlayer(&gs_aDemoDelta[0], &gs_aDemoDelta[1], false);
	}
	mem_zero(&s->m_pPlayer->m_LastSnapshotData, sizeof(s->m_pPlayer->m_LastSnapshotData));
	// never initialised upstream (read only after a successful Load); Rust starts with false
	s->m_pPlayer->m_Sixup = false;
	s->m_Listener.m_pPlayer = s->m_pPlayer;
	if(Listener)
		s->m_pPlayer->SetListener(&s->m_Listener);
	return s;
}
void cpp_demo_player_free(void *p)
{
	SDemoShimPlayer *s = (SDemoShimPlayer *)p;
	s->m_pPlayer->Stop();
	delete s->m_pPlayer;
	delete s;
}
static CDemoPlayer *P(void *p) { return ((SDemoShimPlayer *)p)->m_pPlayer; }

int cpp_demo_player_load(void *p, const char *pFilename, int Type) { return P(p)->Load(&gs_DemoStorage, pFilename, Type); }
const char *cpp_demo_player_error(void *p) { return P(p)->ErrorMessage(); }
void cpp_demo_player_play(void *p) { P(p)->Play(); }
void cpp_demo_player_update(void *p, int RealTime) { P(p)->Update(RealTime != 0); }
int cpp_demo_player_set_pos(void *p, int Tick) { return P(p)->SetPos(Tick); }
int cpp_demo_player_seek_percent(void *p, float Percent) { return P(p)->SeekPercent(Percent); }
int cpp_demo_player_seek_time(void *p, float Seconds) { return P(p)->SeekTime(Seconds); }
int cpp_demo_player_seek_tick(void *p, int Offset) { return P(p)->SeekTick((IDemoPlayer::ETickOffset)Offset); }
void cpp_demo_player_set_speed(void *p, float Speed) { P(p)->SetSpeed(Speed); }
void cpp_demo_player_set_speed_index(void *p, int Index) { P(p)->SetSpeedIndex(Index); }
void cpp_demo_player_adjust_speed_index(void *p, int Offset) { P(p)->AdjustSpeedIndex(Offset); }
void cpp_demo_player_pause(void *p) { P(p)->Pause(); }
void cpp_demo_player_unpause(void *p) { P(p)->Unpause(); }
int cpp_demo_player_extract_map(void *p) { return P(p)->ExtractMap(&gs_DemoStorage); }
void cpp_demo_player_demo_name(void *p, char *pOut, int Size) { P(p)->GetDemoName(pOut, Size); }

int cpp_demo_player_map_data(void *p, unsigned char *pOut, int Cap)
{
	unsigned char *pData = P(p)->GetMapData(&gs_DemoStorage);
	if(!pData)
		return -1;
	int Size = P(p)->m_MapInfo.m_Size;
	mem_copy(pOut, pData, std::min(Size, Cap));
	free(pData);
	return Size;
}

void cpp_demo_player_map_info(void *p, char *pName, int NameSize, int *pHasSha, unsigned char *pSha, unsigned *pCrc, unsigned *pSize)
{
	const CMapInfo *pInfo = P(p)->GetMapInfo();
	str_copy(pName, pInfo->m_aName, NameSize);
	*pHasSha = pInfo->m_Sha256.has_value();
	if(pInfo->m_Sha256.has_value())
		mem_copy(pSha, pInfo->m_Sha256->data, 32);
	*pCrc = pInfo->m_Crc;
	*pSize = pInfo->m_Size;
}

int cpp_demo_player_keyframes(void *p, int64_t *pPos, int *pTicks, int Cap)
{
	const auto &v = P(p)->m_vKeyFrames;
	int n = std::min((int)v.size(), Cap);
	for(int i = 0; i < n; i++)
	{
		pPos[i] = v[i].m_Filepos;
		pTicks[i] = v[i].m_Tick;
	}
	return v.size();
}

void cpp_demo_player_info(void *p, SDemoInfoOut *pOut)
{
	CDemoPlayer *pPlayer = P(p);
	const CDemoPlayer::CPlaybackInfo &I = pPlayer->m_Info;
	pOut->m_LastUpdate = I.m_LastUpdate;
	pOut->m_LastScan = I.m_LastScan;
	pOut->m_CurrentTime = I.m_CurrentTime;
	pOut->m_Paused = I.m_Info.m_Paused;
	pOut->m_LiveDemo = I.m_Info.m_LiveDemo;
	pOut->m_LivePlayback = I.m_Info.m_LivePlayback;
	pOut->m_Speed = I.m_Info.m_Speed;
	pOut->m_FirstTick = I.m_Info.m_FirstTick;
	pOut->m_CurrentTick = I.m_Info.m_CurrentTick;
	pOut->m_LastTick = I.m_Info.m_LastTick;
	pOut->m_NumTimelineMarkers = I.m_Info.m_NumTimelineMarkers;
	for(int i = 0; i < MAX_TIMELINE_MARKERS; i++)
		pOut->m_aTimelineMarkers[i] = i < I.m_Info.m_NumTimelineMarkers ? I.m_Info.m_aTimelineMarkers[i] : 0;
	pOut->m_NextTick = I.m_NextTick;
	pOut->m_PreviousTick = I.m_PreviousTick;
	pOut->m_IntraTick = I.m_IntraTick;
	pOut->m_IntraTickSincePrev = I.m_IntraTickSincePrev;
	pOut->m_TickTime = I.m_TickTime;
	pOut->m_LiveStateUpdating = I.m_LiveStateUpdating;
	pOut->m_LiveStateFailedCount = I.m_LiveStateFailedCount;
	pOut->m_LiveStateUnchangedCount = I.m_LiveStateUnchangedCount;
	pOut->m_IsPlaying = pPlayer->IsPlaying();
	pOut->m_Sixup = pPlayer->IsSixup();
	pOut->m_SpeedIndex = pPlayer->m_SpeedIndex;
	mem_copy(pOut->m_aHeader, &I.m_Header, sizeof(I.m_Header));
	mem_copy(pOut->m_aMarkers, &I.m_TimelineMarkers, sizeof(I.m_TimelineMarkers));
}

int cpp_demo_events(unsigned char *pOut, int Cap)
{
	int n = gs_vDemoEvents.size();
	if(pOut)
		mem_copy(pOut, gs_vDemoEvents.data(), std::min(n, Cap));
	return n;
}
void cpp_demo_events_clear() { gs_vDemoEvents.clear(); }

int cpp_demo_get_demo_info(const char *pFilename, int Type, unsigned char *pHeader, unsigned char *pMarkers, char *pName, int NameSize, int *pHasSha, unsigned char *pSha, unsigned *pCrc, unsigned *pSize, char *pError, int ErrorSize)
{
	CDemoPlayer Player(&gs_aDemoDelta[0], &gs_aDemoDelta[1], false);
	CDemoHeader Header;
	CTimelineMarkers Markers;
	CMapInfo MapInfo;
	pError[0] = '\0';
	bool r = Player.GetDemoInfo(&gs_DemoStorage, pFilename, Type, &Header, &Markers, &MapInfo, nullptr, pError, ErrorSize);
	mem_copy(pHeader, &Header, sizeof(Header));
	mem_copy(pMarkers, &Markers, sizeof(Markers));
	str_copy(pName, MapInfo.m_aName, NameSize);
	*pHasSha = MapInfo.m_Sha256.has_value();
	if(MapInfo.m_Sha256.has_value())
		mem_copy(pSha, MapInfo.m_Sha256->data, 32);
	*pCrc = MapInfo.m_Crc;
	*pSize = MapInfo.m_Size;
	return r;
}

// --- editor -----------------------------------------------------------------

int cpp_demo_slice(const char *pDemo, const char *pDst, int StartTick, int EndTick, int Filter)
{
	CDemoEditor Editor;
	Editor.Init(&gs_aDemoDelta[0], &gs_aDemoDelta[1], &gs_DemoStorage);
	return Editor.Slice(pDemo, pDst, StartTick, EndTick, Filter ? DemoShimFilter : nullptr, nullptr);
}

// --- ghost ------------------------------------------------------------------

void *cpp_demo_ghostrec_new()
{
	CGhostRecorder *p = new CGhostRecorder;
	p->m_pStorage = &gs_DemoStorage;
	return p;
}
void cpp_demo_ghostrec_free(void *p) { delete(CGhostRecorder *)p; }
int cpp_demo_ghostrec_start(void *p, const char *pFilename, const char *pMap, const unsigned char *pSha, const char *pName)
{
	SHA256_DIGEST Sha;
	mem_copy(Sha.data, pSha, 32);
	return ((CGhostRecorder *)p)->Start(pFilename, pMap, Sha, pName);
}
void cpp_demo_ghostrec_write(void *p, int Type, const void *pData, int Size) { ((CGhostRecorder *)p)->WriteData(Type, pData, Size); }
void cpp_demo_ghostrec_stop(void *p, int Ticks, int Time) { ((CGhostRecorder *)p)->Stop(Ticks, Time); }

void *cpp_demo_ghostload_new()
{
	CGhostLoader *p = new CGhostLoader;
	p->m_pStorage = &gs_DemoStorage;
	return p;
}
void cpp_demo_ghostload_free(void *p)
{
	((CGhostLoader *)p)->Close();
	delete(CGhostLoader *)p;
}
int cpp_demo_ghostload_load(void *p, const char *pFilename, const char *pMap, const unsigned char *pSha, unsigned Crc, int Strict)
{
	SHA256_DIGEST Sha;
	mem_copy(Sha.data, pSha, 32);
	g_Config.m_ClRaceGhostStrictMap = Strict;
	return ((CGhostLoader *)p)->Load(pFilename, pMap, Sha, Crc);
}
int cpp_demo_ghostload_next_type(void *p, int *pType) { return ((CGhostLoader *)p)->ReadNextType(pType); }
int cpp_demo_ghostload_read(void *p, int Type, void *pData, int Size) { return ((CGhostLoader *)p)->ReadData(Type, pData, Size); }
void cpp_demo_ghostload_close(void *p) { ((CGhostLoader *)p)->Close(); }
void cpp_demo_ghostload_info(void *p, char *pOwner, char *pMap, int *pTicks, int *pTime)
{
	const CGhostInfo *pInfo = ((CGhostLoader *)p)->GetInfo();
	str_copy(pOwner, pInfo->m_aOwner, MAX_NAME_LENGTH);
	str_copy(pMap, pInfo->m_aMap, 64);
	*pTicks = pInfo->m_NumTicks;
	*pTime = pInfo->m_Time;
}
int cpp_demo_ghost_get_info(const char *pFilename, const char *pMap, const unsigned char *pSha, unsigned Crc, int Strict, char *pOwner, char *pGhostMap, int *pTicks, int *pTime)
{
	CGhostLoader Loader;
	Loader.m_pStorage = &gs_DemoStorage;
	SHA256_DIGEST Sha;
	mem_copy(Sha.data, pSha, 32);
	g_Config.m_ClRaceGhostStrictMap = Strict;
	CGhostInfo Info;
	if(!Loader.GetGhostInfo(pFilename, &Info, pMap, Sha, Crc))
		return 0;
	str_copy(pOwner, Info.m_aOwner, MAX_NAME_LENGTH);
	str_copy(pGhostMap, Info.m_aMap, 64);
	*pTicks = Info.m_NumTicks;
	*pTime = Info.m_Time;
	return 1;
}
}
