// Parity shim for the `client` module (crates/parity/tests/client.rs).
// @generated above the marker by scripts/gen_client_parity_shim.py from
// vendor/ddnet; the part below the marker is hand-written and preserved.

#include <base/dbg.h>
#include <base/hash.h>
#include <base/hash_ctxt.h>
#include <base/log.h>
#include <base/math.h>
#include <base/mem.h>
#include <base/net.h>
#include <base/secure.h>
#include <base/str.h>
#include <base/time.h>

#include <engine/message.h>
#include <engine/serverbrowser.h>
#include <engine/shared/network.h>
#include <engine/shared/packer.h>
#include <engine/shared/protocol.h>
#include <engine/shared/protocol7.h>
#include <engine/shared/protocol_ex.h>
#include <engine/shared/protocolglue.h>
#include <engine/shared/uuid_manager.h>
#include <engine/storage.h>

#include <generated/protocol.h>
#include <generated/protocol7.h>
#include <generated/protocolglue.h>

#include <cstdint>
#include <optional>
#include <tuple>

static int64_t gs_ClientFakeNow = 0;
static int64_t cpp_client_time_get_hook() { return gs_ClientFakeNow; }

#define private public
#include <engine/client/graph.h>
#include <engine/client/smooth_time.h>
#undef private

#define time_get cpp_client_time_get_hook
#include <engine/client/graph.cpp>
#include <engine/client/smooth_time.cpp>
#undef time_get

class CServerCapabilities
{
public:
	bool m_ChatTimeoutCode = false;
	bool m_AnyPlayerFlag = false;
	bool m_PingEx = false;
	bool m_AllowDummy = false;
	bool m_SyncWeaponInput = false;
};

static inline bool RepackMsg(const CMsgPacker *pMsg, CPacker &Packer, bool Sixup)
{
	int MsgId = pMsg->m_MsgId;
	Packer.Reset();

	if(Sixup && !pMsg->m_NoTranslate)
	{
		if(pMsg->m_System)
		{
			if(MsgId >= OFFSET_UUID)
				;
			else if(MsgId == NETMSG_INFO || MsgId == NETMSG_REQUEST_MAP_DATA)
				;
			else if(MsgId == NETMSG_READY)
				MsgId = protocol7::NETMSG_READY;
			else if(MsgId == NETMSG_RCON_CMD)
				MsgId = protocol7::NETMSG_RCON_CMD;
			else if(MsgId == NETMSG_ENTERGAME)
				MsgId = protocol7::NETMSG_ENTERGAME;
			else if(MsgId == NETMSG_INPUT)
				MsgId = protocol7::NETMSG_INPUT;
			else if(MsgId == NETMSG_RCON_AUTH)
				MsgId = protocol7::NETMSG_RCON_AUTH;
			else if(MsgId == NETMSG_PING)
				MsgId = protocol7::NETMSG_PING;
			else
			{
				log_error("net", "0.7 DROP send sys %d", MsgId);
				return false;
			}
		}
		else
		{
			if(MsgId >= 0 && MsgId < OFFSET_UUID)
				MsgId = Msg_SixToSeven(MsgId);

			if(MsgId < 0)
				return false;
		}
	}

	if(pMsg->m_MsgId < OFFSET_UUID)
	{
		Packer.AddInt((MsgId << 1) | (pMsg->m_System ? 1 : 0));
	}
	else
	{
		Packer.AddInt(pMsg->m_System ? 1 : 0); // NETMSG_EX, NETMSGTYPE_EX
		g_UuidManager.PackUuid(pMsg->m_MsgId, &Packer);
	}
	Packer.AddRaw(pMsg->Data(), pMsg->Size());

	return true;
}

static void GenerateTimeoutCode(char *pBuffer, unsigned Size, char *pSeed, const NETADDR *pAddrs, int NumAddrs, bool Dummy)
{
	MD5_CTX Md5;
	md5_init(&Md5);
	const char *pDummy = Dummy ? "dummy" : "normal";
	md5_update(&Md5, (unsigned char *)pDummy, str_length(pDummy) + 1);
	md5_update(&Md5, (unsigned char *)pSeed, str_length(pSeed) + 1);
	for(int i = 0; i < NumAddrs; i++)
	{
		md5_update(&Md5, (unsigned char *)&pAddrs[i], sizeof(pAddrs[i]));
	}
	MD5_DIGEST Digest = md5_finish(&Md5);

	unsigned short aRandom[8];
	mem_copy(aRandom, Digest.data, sizeof(aRandom));
	generate_password(pBuffer, Size, aRandom, 8);
}

static void FormatMapDownloadFilename(const char *pName, const std::optional<SHA256_DIGEST> &Sha256, int Crc, bool Temp, char *pBuffer, int BufferSize)
{
	char aSuffix[32];
	if(Temp)
	{
		IStorage::FormatTmpPath(aSuffix, sizeof(aSuffix), "");
	}
	else
	{
		str_copy(aSuffix, ".map");
	}

	if(Sha256.has_value())
	{
		char aSha256[SHA256_MAXSTRSIZE];
		sha256_str(Sha256.value(), aSha256, sizeof(aSha256));
		str_format(pBuffer, BufferSize, "downloadedmaps/%s_%s%s", pName, aSha256, aSuffix);
	}
	else
	{
		str_format(pBuffer, BufferSize, "downloadedmaps/%s_%08x%s", pName, Crc, aSuffix);
	}
}

static CServerCapabilities GetServerCapabilities(int Version, int Flags, bool Sixup)
{
	CServerCapabilities Result;
	bool DDNet = false;
	if(Version >= 1)
	{
		DDNet = Flags & SERVERCAPFLAG_DDNET;
	}
	Result.m_ChatTimeoutCode = DDNet;
	Result.m_AnyPlayerFlag = !Sixup;
	Result.m_PingEx = false;
	Result.m_AllowDummy = true;
	Result.m_SyncWeaponInput = false;
	if(Version >= 1)
	{
		Result.m_ChatTimeoutCode = Flags & SERVERCAPFLAG_CHATTIMEOUTCODE;
	}
	if(Version >= 2)
	{
		Result.m_AnyPlayerFlag = Flags & SERVERCAPFLAG_ANYPLAYERFLAG;
	}
	if(Version >= 3)
	{
		Result.m_PingEx = Flags & SERVERCAPFLAG_PINGEX;
	}
	if(Version >= 4)
	{
		Result.m_AllowDummy = Flags & SERVERCAPFLAG_ALLOWDUMMY;
	}
	if(Version >= 5)
	{
		Result.m_SyncWeaponInput = Flags & SERVERCAPFLAG_SYNCWEAPONINPUT;
	}
	return Result;
}

typedef std::tuple<int, int, int> TVersion;
static const TVersion gs_InvalidVersion = std::make_tuple(-1, -1, -1);

static TVersion ToVersion(char *pStr)
{
	int aVersion[3] = {0, 0, 0};
	const char *p = strtok(pStr, ".");

	for(int i = 0; i < 3 && p; ++i)
	{
		if(!str_isallnum(p))
			return gs_InvalidVersion;

		aVersion[i] = str_toint(p);
		p = strtok(nullptr, ".");
	}

	if(p)
		return gs_InvalidVersion;

	return std::make_tuple(aVersion[0], aVersion[1], aVersion[2]);
}

// The members of CClient that TranslateSysMsg touches.
struct CShimTranslationContext
{
	int m_MapdownloadTotalsize = 0;
	int m_MapDownloadChunkSize = 0;
	int m_MapDownloadChunksPerRequest = 0;
};
class CShimSixup
{
public:
	CShimTranslationContext m_TranslationContext;
	CServerInfo m_CurrentServerInfo = {};
	int TranslateSysMsg(int *pMsgId, bool System, CUnpacker *pUnpacker, CPacker *pPacker, CNetChunk *pPacket, bool *pIsExMsg);
};

int CShimSixup::TranslateSysMsg(int *pMsgId, bool System, CUnpacker *pUnpacker, CPacker *pPacker, CNetChunk *pPacket, bool *pIsExMsg)
{
	*pIsExMsg = false;
	if(!System)
		return -1;

	// ddnet ex
	if(*pMsgId > NETMSG_WHATIS && *pMsgId < NETMSG_RCON_CMD_GROUP_END)
	{
		*pIsExMsg = true;
		return 0;
	}

	pPacker->Reset();

	if(*pMsgId == protocol7::NETMSG_MAP_CHANGE)
	{
		*pMsgId = NETMSG_MAP_CHANGE;
		const char *pMapName = pUnpacker->GetString(CUnpacker::SANITIZE_CC | CUnpacker::SKIP_START_WHITESPACES);
		int MapCrc = pUnpacker->GetInt();
		int Size = pUnpacker->GetInt();
		m_TranslationContext.m_MapDownloadChunksPerRequest = pUnpacker->GetInt();
		int ChunkSize = pUnpacker->GetInt();
		// void *pSha256 = pUnpacker->GetRaw(); // probably safe to ignore
		pPacker->AddString(pMapName, 0);
		pPacker->AddInt(MapCrc);
		pPacker->AddInt(Size);
		m_TranslationContext.m_MapdownloadTotalsize = Size;
		m_TranslationContext.m_MapDownloadChunkSize = ChunkSize;
		return 0;
	}
	else if(*pMsgId == protocol7::NETMSG_SERVERINFO)
	{
		// side effect only
		// this is a 0.7 only message and not handled in 0.6 code
		*pMsgId = -1;
		net_addr_str(&pPacket->m_Address, m_CurrentServerInfo.m_aAddress, sizeof(m_CurrentServerInfo.m_aAddress), true);
		str_copy(m_CurrentServerInfo.m_aVersion, pUnpacker->GetString(CUnpacker::SANITIZE_CC | CUnpacker::SKIP_START_WHITESPACES));
		str_copy(m_CurrentServerInfo.m_aName, pUnpacker->GetString(CUnpacker::SANITIZE_CC | CUnpacker::SKIP_START_WHITESPACES));
		str_clean_whitespaces(m_CurrentServerInfo.m_aName);
		pUnpacker->GetString(CUnpacker::SANITIZE_CC | CUnpacker::SKIP_START_WHITESPACES); // Hostname
		pUnpacker->GetString(CUnpacker::SANITIZE_CC | CUnpacker::SKIP_START_WHITESPACES); // Map, determined based on filename
		str_copy(m_CurrentServerInfo.m_aGameType, pUnpacker->GetString(CUnpacker::SANITIZE_CC | CUnpacker::SKIP_START_WHITESPACES));
		int Flags = pUnpacker->GetInt();
		if(Flags & SERVER_FLAG_PASSWORD)
			m_CurrentServerInfo.m_Flags |= SERVER_FLAG_PASSWORD;
		// ddnets http master server handles timescore for us already
		// if(Flags&SERVER_FLAG_TIMESCORE)
		// 	m_CurrentServerInfo.m_Flags |= SERVER_FLAG_TIMESCORE;
		pUnpacker->GetInt(); // Server level
		m_CurrentServerInfo.m_NumPlayers = pUnpacker->GetInt();
		m_CurrentServerInfo.m_MaxPlayers = pUnpacker->GetInt();
		m_CurrentServerInfo.m_NumClients = pUnpacker->GetInt();
		m_CurrentServerInfo.m_MaxClients = pUnpacker->GetInt();
		return 0;
	}
	else if(*pMsgId == protocol7::NETMSG_RCON_AUTH_ON)
	{
		*pMsgId = NETMSG_RCON_AUTH_STATUS;
		pPacker->AddInt(1); // authed
		pPacker->AddInt(1); // cmdlist
		return 0;
	}
	else if(*pMsgId == protocol7::NETMSG_RCON_AUTH_OFF)
	{
		*pMsgId = NETMSG_RCON_AUTH_STATUS;
		pPacker->AddInt(0); // authed
		pPacker->AddInt(0); // cmdlist
		return 0;
	}
	else if(*pMsgId == protocol7::NETMSG_MAP_DATA)
	{
		// not binary compatible but translation happens on unpack
		*pMsgId = NETMSG_MAP_DATA;
	}
	else if(*pMsgId >= protocol7::NETMSG_CON_READY && *pMsgId <= protocol7::NETMSG_INPUTTIMING)
	{
		*pMsgId = *pMsgId - 1;
	}
	else if(*pMsgId == protocol7::NETMSG_RCON_LINE)
	{
		*pMsgId = NETMSG_RCON_LINE;
	}
	else if(*pMsgId == protocol7::NETMSG_RCON_CMD_ADD)
	{
		*pMsgId = NETMSG_RCON_CMD_ADD;
	}
	else if(*pMsgId == protocol7::NETMSG_RCON_CMD_REM)
	{
		*pMsgId = NETMSG_RCON_CMD_REM;
	}
	else if(*pMsgId == protocol7::NETMSG_PING_REPLY)
	{
		*pMsgId = NETMSG_PING_REPLY;
	}
	else if(*pMsgId == protocol7::NETMSG_MAPLIST_ENTRY_ADD || *pMsgId == protocol7::NETMSG_MAPLIST_ENTRY_REM)
	{
		// This is just a nice to have so silently dropping that is fine
		return -1;
	}
	else if(*pMsgId >= NETMSG_INFO && *pMsgId <= NETMSG_MAP_DATA)
	{
		return -1; // same in 0.6 and 0.7
	}
	else if(*pMsgId < OFFSET_UUID)
	{
		dbg_msg("sixup", "drop unknown sys msg=%d", *pMsgId);
		return -1;
	}

	return -1;
}

// ---- hand-written below ----

// ---- smooth time ----
extern "C" void *cpp_client_st_new() { return new CSmoothTime(); }
extern "C" void cpp_client_st_free(void *p) { delete(CSmoothTime *)p; }
extern "C" void cpp_client_st_init(void *p, long long Target, long long Now)
{
	gs_ClientFakeNow = Now;
	((CSmoothTime *)p)->Init(Target);
}
extern "C" void cpp_client_st_set_adjust_speed(void *p, int Dir, float Value) { ((CSmoothTime *)p)->SetAdjustSpeed((CSmoothTime::EAdjustDirection)Dir, Value); }
extern "C" long long cpp_client_st_get(void *p, long long Now) { return ((CSmoothTime *)p)->Get(Now); }
extern "C" void cpp_client_st_update(void *p, void *pGraph, long long Target, int TimeLeft, int Dir, long long Now)
{
	gs_ClientFakeNow = Now;
	((CSmoothTime *)p)->Update((CGraph *)pGraph, Target, TimeLeft, (CSmoothTime::EAdjustDirection)Dir);
}
extern "C" void cpp_client_st_update_margin(void *p, long long Margin) { ((CSmoothTime *)p)->UpdateMargin(Margin); }
extern "C" void cpp_client_st_state(void *p, long long *pOut4, int *pSpike, float *pSpeed2)
{
	CSmoothTime *s = (CSmoothTime *)p;
	pOut4[0] = s->m_Snap;
	pOut4[1] = s->m_Current;
	pOut4[2] = s->m_Target;
	pOut4[3] = s->m_Margin;
	*pSpike = s->m_SpikeCounter;
	pSpeed2[0] = s->m_aAdjustSpeed[0];
	pSpeed2[1] = s->m_aAdjustSpeed[1];
}

// ---- graph ----
static_assert(sizeof(CGraph::CEntry) == 32, "CEntry size assumed by the Rust graph");
extern "C" void *cpp_client_graph_new(int MaxEntries, int Precision, int Summary) { return new CGraph(MaxEntries, Precision, Summary != 0); }
extern "C" void cpp_client_graph_free(void *p) { delete(CGraph *)p; }
extern "C" void cpp_client_graph_init(void *p, float Min, float Max) { ((CGraph *)p)->Init(Min, Max); }
extern "C" void cpp_client_graph_insert(void *p, long long Time, float Value, float r, float g, float b, float a) { ((CGraph *)p)->InsertAt(Time, Value, ColorRGBA(r, g, b, a)); }
extern "C" void cpp_client_graph_scale(void *p, long long Wanted) { ((CGraph *)p)->Scale(Wanted); }
// stats: rendered total time, average, min/max axis, min/max value; entries:
// time, value bits, 4 color bits, apply color (7 values each); returns the
// number of entries, writes the index of the first scaled one (-1 none).
extern "C" int cpp_client_graph_dump(void *p, long long *pStats, long long *pEntries, int MaxEntries, int *pFirstScaled)
{
	CGraph *g = (CGraph *)p;
	auto Bits = [](float f) { long long v = 0; mem_copy(&v, &f, sizeof(f)); return v; };
	pStats[0] = g->m_RenderedTotalTime;
	pStats[1] = Bits(g->m_Average);
	pStats[2] = Bits(g->m_MinAxis);
	pStats[3] = Bits(g->m_MaxAxis);
	pStats[4] = Bits(g->m_MinValue);
	pStats[5] = Bits(g->m_MaxValue);
	*pFirstScaled = -1;
	int n = 0;
	for(CGraph::CEntry *e = g->m_Entries.First(); e && n < MaxEntries; e = g->m_Entries.Next(e), n++)
	{
		if(e == g->m_pFirstScaled)
			*pFirstScaled = n;
		long long *o = pEntries + n * 7;
		o[0] = e->m_Time;
		o[1] = Bits(e->m_Value);
		o[2] = Bits(e->m_Color.r);
		o[3] = Bits(e->m_Color.g);
		o[4] = Bits(e->m_Color.b);
		o[5] = Bits(e->m_Color.a);
		o[6] = e->m_ApplyColor;
	}
	return n;
}

// ---- tick arithmetic (the expressions of CClient members, verbatim) ----
extern "C" int cpp_client_prediction_time(long long PredictedTime, long long GameTime)
{
	return (int)((PredictedTime - GameTime) * 1000 / (float)time_freq());
}
extern "C" int cpp_client_prediction_tick(int PredictionTime, int AntiPingLimit, int AntiPingPercent, int PredGameTick, int GameTick)
{
	const int GameTickSpeed = SERVER_TICK_SPEED;
	int PredictionTick = PredictionTime * GameTickSpeed / 1000.0f;
	int PredictionMin = AntiPingLimit * GameTickSpeed / 1000.0f;
	if(AntiPingLimit == 0)
	{
		float PredictionPercentage = 1 - AntiPingPercent / 100.0f;
		PredictionMin = std::floor(PredictionTick * PredictionPercentage);
	}
	if(PredictionMin > PredictionTick - 1)
		PredictionMin = PredictionTick - 1;
	if(PredictionMin <= 0)
		return PredGameTick;
	PredictionTick = PredGameTick - PredictionMin;
	if(PredictionTick < GameTick + 1)
		PredictionTick = GameTick + 1;
	return PredictionTick;
}
extern "C" void cpp_client_smooth_tick(long long GameTime, long long PredTime, float MixAmount, int *pSmoothTick, float *pSmoothIntraTick)
{
	const int GameTickSpeed = SERVER_TICK_SPEED;
	int64_t SmoothTime = std::clamp((int64_t)(GameTime + (int64_t)(MixAmount * (PredTime - GameTime))), (int64_t)GameTime, (int64_t)PredTime);
	*pSmoothTick = (int)(SmoothTime * GameTickSpeed / time_freq()) + 1;
	*pSmoothIntraTick = (SmoothTime - (*pSmoothTick - 1) * time_freq() / GameTickSpeed) / (float)(time_freq() / GameTickSpeed);
}
extern "C" void cpp_client_intra_ticks(int CurTick, int PrevTick, long long Now, long long PredNow, float *pOut4, int *pNewPredTick)
{
	const int GameTickSpeed = SERVER_TICK_SPEED;
	int64_t CurTickStart = CurTick * time_freq() / GameTickSpeed;
	int64_t PrevTickStart = PrevTick * time_freq() / GameTickSpeed;
	int PrevPredTick = (int)(PredNow * GameTickSpeed / time_freq());
	int NewPredTick = PrevPredTick + 1;
	pOut4[0] = (Now - PrevTickStart) / (float)(CurTickStart - PrevTickStart);
	pOut4[1] = (Now - PrevTickStart) / (float)time_freq();
	pOut4[2] = (Now - PrevTickStart) / (float)(time_freq() / GameTickSpeed);
	int64_t CurPredTickStart = NewPredTick * time_freq() / GameTickSpeed;
	int64_t PrevPredTickStart = PrevPredTick * time_freq() / GameTickSpeed;
	pOut4[3] = (PredNow - PrevPredTickStart) / (float)(CurPredTickStart - PrevPredTickStart);
	*pNewPredTick = NewPredTick;
}
extern "C" long long cpp_client_snapshot_time_left(int GameTick, long long Now)
{
	int64_t TickStart = GameTick * time_freq() / SERVER_TICK_SPEED;
	int64_t TimeLeft = (TickStart - Now) * 1000 / time_freq();
	return TimeLeft;
}
extern "C" long long cpp_client_input_timing_target(long long PredictedTime, long long Now, long long Time, int TimeLeft)
{
	int64_t Target = PredictedTime + (Now - Time);
	Target = Target - (int64_t)((TimeLeft / 1000.0f) * time_freq());
	return Target;
}

// ---- free functions of client.cpp ----
extern "C" int cpp_client_repack(int MsgId, int System, int NoTranslate, const unsigned char *pData, int Size, int Sixup, unsigned char *pOut, int *pOutSize)
{
	CMsgPacker Msg(MsgId, System != 0, NoTranslate != 0);
	Msg.AddRaw(pData, Size);
	CPacker Pack;
	if(!RepackMsg(&Msg, Pack, Sixup != 0))
		return 0;
	*pOutSize = Pack.Size();
	mem_copy(pOut, Pack.Data(), Pack.Size());
	return 1;
}
extern "C" void cpp_client_timeout_code(const char *pSeed, const unsigned char *pAddrs, int NumAddrs, int Dummy, char *pOut, int OutSize)
{
	char aSeed[64];
	str_copy(aSeed, pSeed);
	NETADDR aAddrs[16];
	mem_copy(aAddrs, pAddrs, NumAddrs * sizeof(NETADDR));
	GenerateTimeoutCode(pOut, OutSize, aSeed, aAddrs, NumAddrs, Dummy != 0);
}
extern "C" void cpp_client_map_download_filename(const char *pName, int HasSha, const unsigned char *pSha, int Crc, int Temp, char *pOut, int OutSize)
{
	std::optional<SHA256_DIGEST> Sha;
	if(HasSha)
	{
		SHA256_DIGEST d;
		mem_copy(d.data, pSha, sizeof(d.data));
		Sha = d;
	}
	FormatMapDownloadFilename(pName, Sha, Crc, Temp != 0, pOut, OutSize);
}
extern "C" int cpp_client_server_caps(int Version, int Flags, int Sixup)
{
	CServerCapabilities c = GetServerCapabilities(Version, Flags, Sixup != 0);
	return c.m_ChatTimeoutCode | c.m_AnyPlayerFlag << 1 | c.m_PingEx << 2 | c.m_AllowDummy << 3 | c.m_SyncWeaponInput << 4;
}
extern "C" void cpp_client_to_version(const char *pStr, int *pOut3)
{
	char aBuf[64];
	str_copy(aBuf, pStr);
	TVersion v = ToVersion(aBuf);
	pOut3[0] = std::get<0>(v);
	pOut3[1] = std::get<1>(v);
	pOut3[2] = std::get<2>(v);
}
extern "C" int cpp_client_valid_filename(const char *pStr) { return str_valid_filename(pStr); }
extern "C" int cpp_client_player_flags_six_to_seven(int Flags) { return PlayerFlags_SixToSeven(Flags); }

// TranslateSysMsg: pCtx3 in/out (total size, chunk size, chunks per request);
// writes the packer bytes and the touched CServerInfo fields.
extern "C" int cpp_client_translate_sys(int *pMsgId, int System, const unsigned char *pData, int Size, const unsigned char *pAddr,
	int *pCtx3, int *pIsEx, unsigned char *pPacked, int *pPackedSize, int *pUnpackerPos, char *pInfoStrings, int *pInfoInts)
{
	static CShimSixup s_Shim;
	s_Shim.m_TranslationContext.m_MapdownloadTotalsize = pCtx3[0];
	s_Shim.m_TranslationContext.m_MapDownloadChunkSize = pCtx3[1];
	s_Shim.m_TranslationContext.m_MapDownloadChunksPerRequest = pCtx3[2];
	s_Shim.m_CurrentServerInfo = {};
	CUnpacker Up;
	Up.Reset(pData, Size);
	CPacker Packer;
	Packer.Reset();
	CNetChunk Packet = {};
	mem_copy(&Packet.m_Address, pAddr, sizeof(NETADDR));
	bool IsEx = false;
	int Result = s_Shim.TranslateSysMsg(pMsgId, System != 0, &Up, &Packer, &Packet, &IsEx);
	*pIsEx = IsEx;
	pCtx3[0] = s_Shim.m_TranslationContext.m_MapdownloadTotalsize;
	pCtx3[1] = s_Shim.m_TranslationContext.m_MapDownloadChunkSize;
	pCtx3[2] = s_Shim.m_TranslationContext.m_MapDownloadChunksPerRequest;
	*pPackedSize = Packer.Size();
	mem_copy(pPacked, Packer.Data(), Packer.Size());
	*pUnpackerPos = Up.Error() ? -1 : (int)(Up.CompleteData() ? 0 : 0);
	const CServerInfo &I = s_Shim.m_CurrentServerInfo;
	str_format(pInfoStrings, 512, "%s|%s|%s|%s", I.m_aAddress, I.m_aVersion, I.m_aName, I.m_aGameType);
	pInfoInts[0] = I.m_Flags;
	pInfoInts[1] = I.m_NumPlayers;
	pInfoInts[2] = I.m_MaxPlayers;
	pInfoInts[3] = I.m_NumClients;
	pInfoInts[4] = I.m_MaxClients;
	pInfoInts[5] = Up.Error();
	return Result;
}
