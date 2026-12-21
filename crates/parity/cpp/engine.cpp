// Parity shim for the `engine` module (crates/parity/tests/engine.rs).
//
// engine/client/serverbrowser.cpp and serverbrowser_http.cpp are #included
// here (not listed in engine.list) with these redirections:
//   time_get()                       -> settable fake clock
//   secure_random_fill/_rand_below   -> deterministic byte stream
//   m_pNetClient (CNetClient)        -> recorder of sent connless chunks
//   m_pConsole (IConsole)            -> recorder of printed lines
// The ping cache and the HTTP server list are fakes (see below); everything
// else is the upstream code. ProcessServerInfo/PreprocessConnlessPacket7
// live in client.cpp, which cannot be compiled without the whole client, so
// their bodies are copied verbatim (marked below).

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <deque>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>

#define private public
#define protected public
#include <base/dbg.h>
#include <base/hash.h>
#include <base/math.h>
#include <base/hash_ctxt.h>
#include <base/log.h>
#include <base/mem.h>
#include <base/net.h>
#include <base/secure.h>
#include <base/str.h>
#include <base/time.h>

#include <engine/config.h>
#include <engine/console.h>
#include <engine/engine.h>
#include <engine/external/json-parser/json.h>
#include <engine/favorites.h>
#include <engine/friends.h>
#include <engine/http.h>
#include <engine/shared/config.h>
#include <engine/shared/json.h>
#include <engine/shared/jsonwriter.h>
#include <engine/shared/masterserver.h>
#include <engine/shared/network.h>
#include <engine/shared/packer.h>
#include <engine/shared/protocol.h>
#include <engine/shared/serverinfo.h>
#include <engine/storage.h>

#define class struct
#include <engine/client/friends.h>
#undef class
#include <engine/client/serverbrowser.h>
#include <engine/client/serverbrowser_http.h>
#include <engine/client/serverbrowser_ping_cache.h>
#undef protected
#undef private

// ---------------------------------------------------------------- hooks

static int64_t gs_EngineNow = 1000000000000LL;
static uint64_t gs_EngineRand = 1;

static int64_t cpp_engine_time_get_hook() { return gs_EngineNow; }

static void cpp_engine_random_fill_hook(void *pBytes, unsigned Length)
{
	unsigned char *p = (unsigned char *)pBytes;
	for(unsigned i = 0; i < Length; i++)
	{
		gs_EngineRand = gs_EngineRand * 6364136223846793005ULL + 1442695040888963407ULL;
		p[i] = (unsigned char)(gs_EngineRand >> 56);
	}
}

static int cpp_engine_rand_below_hook(int below)
{
	unsigned int mask = below - 1;
	mask |= mask >> 1;
	mask |= mask >> 2;
	mask |= mask >> 4;
	mask |= mask >> 8;
	mask |= mask >> 16;
	while(true)
	{
		unsigned int n;
		cpp_engine_random_fill_hook(&n, sizeof(n));
		n &= mask;
		if((int)n < below)
			return n;
	}
}

static std::string gs_Sent;
static std::string gs_Printed;
static int gs_NetType = NETTYPE_IPV4 | NETTYPE_IPV6;

static std::string Hex(const void *pData, int Size)
{
	std::string s;
	char aBuf[4];
	for(int i = 0; i < Size; i++)
	{
		str_format(aBuf, sizeof(aBuf), "%02x", ((const unsigned char *)pData)[i]);
		s += aBuf;
	}
	return s;
}

struct CShimNet
{
	int Send(CNetChunk *pChunk)
	{
		char aAddr[NETADDR_MAXSTRSIZE];
		net_addr_str(&pChunk->m_Address, aAddr, sizeof(aAddr), true);
		char aBuf[128];
		str_format(aBuf, sizeof(aBuf), "send t=%u a=%s f=%d x=", pChunk->m_Address.type, aAddr, pChunk->m_Flags);
		gs_Sent += aBuf;
		gs_Sent += Hex(pChunk->m_aExtraData, 2);
		gs_Sent += " d=";
		gs_Sent += Hex(pChunk->m_pData, pChunk->m_DataSize);
		gs_Sent += "\n";
		return 0;
	}
	int NetType() const { return gs_NetType; }
};
static CShimNet gs_ShimNet;
struct CShimNetPtr
{
	CShimNet *operator->() const { return &gs_ShimNet; }
	CShimNetPtr &operator=(CNetClient *) { return *this; }
};
static CShimNetPtr gs_ShimNetPtr;

struct CShimConsole
{
	template<typename... T>
	void Register(T...)
	{
	}
	void Print(int Level, const char *pFrom, const char *pStr)
	{
		char aBuf[1024];
		str_format(aBuf, sizeof(aBuf), "print %d %s %s\n", Level, pFrom, pStr);
		gs_Printed += aBuf;
	}
};
static CShimConsole gs_ShimConsole;
struct CShimConsolePtr
{
	CShimConsole *operator->() const { return &gs_ShimConsole; }
	CShimConsolePtr &operator=(IConsole *) { return *this; }
	operator IConsole *() const { return nullptr; }
};
static CShimConsolePtr gs_ShimConsolePtr;

// ---------------------------------------------------------------- fakes

class CFakePingCache : public IServerBrowserPingCache
{
public:
	std::unordered_map<NETADDR, int> m_Entries;
	void Load() override {}
	int NumEntries() const override { return m_Entries.size(); }
	void CachePing(const NETADDR &Addr, int Ping) override
	{
		NETADDR StoredAddr = Addr;
		StoredAddr.type &= ~NETTYPE_TW7;
		StoredAddr.port = 0;
		m_Entries[StoredAddr] = Ping;
	}
	int GetPing(const NETADDR *pAddrs, int NumAddrs) const override
	{
		int Ping = -1;
		for(int i = 0; i < NumAddrs; i++)
		{
			NETADDR LookupAddr = pAddrs[i];
			LookupAddr.type &= ~NETTYPE_TW7;
			LookupAddr.port = 0;
			auto Entry = m_Entries.find(LookupAddr);
			if(Entry == m_Entries.end())
				continue;
			if(Ping == -1 || Entry->second < Ping)
				Ping = Entry->second;
		}
		return Ping;
	}
};

IServerBrowserPingCache *CreateServerBrowserPingCache(IConsole *pConsole, IStorage *pStorage)
{
	return new CFakePingCache();
}

class CFakeHttp : public IServerBrowserHttp
{
public:
	std::vector<CServerInfo> m_vServers;
	bool m_Refreshing = false;
	bool m_Error = false;
	const char *m_pBestUrl = nullptr;
	void Shutdown() override {}
	void Update() override {}
	bool IsRefreshing() const override { return m_Refreshing; }
	bool IsError() const override { return m_Error; }
	void Refresh() override {}
	bool GetBestUrl(const char **pBestUrl) const override
	{
		*pBestUrl = m_pBestUrl;
		return m_pBestUrl == nullptr;
	}
	int NumServers() const override { return m_vServers.size(); }
	const CServerInfo &Server(int Index) const override { return m_vServers[Index]; }
};

// Only referenced by the CChooseMaster job, which the tests never run.
std::unique_ptr<IHttpRequest> CreateHttpRequest(const char *pUrl) { return nullptr; }
void IHttpRequest::Wait() {}
json_value *IHttpRequest::ResultJson() const { return nullptr; }
std::optional<int64_t> IHttpRequest::ResultAgeSeconds() const { return std::nullopt; }

// ---------------------------------------------------------------- upstream

#define private public
#define protected public
#define time_get cpp_engine_time_get_hook
#define secure_random_fill cpp_engine_random_fill_hook
#define secure_rand_below cpp_engine_rand_below_hook
#define m_pNetClient gs_ShimNetPtr
#define m_pConsole gs_ShimConsolePtr
#include <engine/client/serverbrowser.cpp>
#undef m_pConsole
#undef m_pNetClient
#include <engine/client/serverbrowser_http.cpp>
#undef secure_rand_below
#undef secure_random_fill
#undef time_get
#undef protected
#undef private

// ---------------------------------------------------------------- helpers

static std::string gs_Out;

static const char *Ret(const std::string &s)
{
	gs_Out = s;
	return gs_Out.c_str();
}

static std::string Fmt(const char *pFmt, ...)
{
	char aBuf[4096];
	va_list Args;
	va_start(Args, pFmt);
	vsnprintf(aBuf, sizeof(aBuf), pFmt, Args);
	va_end(Args);
	return aBuf;
}

static unsigned FloatBits(float f)
{
	unsigned u;
	mem_copy(&u, &f, sizeof(u));
	return u;
}

static void DumpJson(const json_value *p, std::string &s)
{
	switch(p->type)
	{
	case json_none: s += "?"; break;
	case json_object:
		s += "{";
		for(unsigned i = 0; i < p->u.object.length; i++)
		{
			s += Hex(p->u.object.values[i].name, p->u.object.values[i].name_length);
			s += ":";
			DumpJson(p->u.object.values[i].value, s);
			s += ",";
		}
		s += "}";
		break;
	case json_array:
		s += "[";
		for(unsigned i = 0; i < p->u.array.length; i++)
		{
			DumpJson(p->u.array.values[i], s);
			s += ",";
		}
		s += "]";
		break;
	case json_integer: s += Fmt("i%lld", (long long)p->u.integer); break;
	case json_double:
	{
		uint64_t Bits;
		mem_copy(&Bits, &p->u.dbl, sizeof(Bits));
		s += Fmt("d%016llx", (unsigned long long)Bits);
		break;
	}
	case json_string: s += "s" + Hex(p->u.string.ptr, p->u.string.length); break;
	case json_boolean: s += p->u.boolean ? "t" : "f"; break;
	case json_null: s += "n"; break;
	}
}

static std::string DumpClient(const CServerInfo::CClient &C)
{
	std::string s = Fmt(" c name=%s clan=%s country=%d score=%d p=%d afk=%d fs=%d skin=%s csc=%d,%d,%d s7=", C.m_aName, C.m_aClan, C.m_Country, C.m_Score, C.m_Player, C.m_Afk, C.m_FriendState, C.m_aSkin, C.m_CustomSkinColors, C.m_CustomSkinColorBody, C.m_CustomSkinColorFeet);
	for(int p = 0; p < protocol7::NUM_SKINPARTS; p++)
		s += Fmt("%s/%d/%d,", C.m_aaSkin7[p], C.m_aUseCustomSkinColor7[p], C.m_aCustomSkinColor7[p]);
	return s + "\n";
}

static std::string DumpInfo(const CServerInfo &I)
{
	std::string s = Fmt("idx=%d type=%d rp=%llu na=%d addrs=", I.m_ServerIndex, I.m_Type, (unsigned long long)I.m_ReceivedPackets, I.m_NumAddresses);
	for(int i = 0; i < I.m_NumAddresses && i < MAX_SERVER_ADDRESSES; i++)
	{
		char aAddr[NETADDR_URL_MAXSTRSIZE];
		net_addr_url_str(&I.m_aAddresses[i], aAddr, sizeof(aAddr), true);
		s += aAddr;
		s += ",";
	}
	s += Fmt(" qs=%d fs=%d fn=%d mc=%d nc=%d mp=%d np=%d fl=%d sk=%d fav=%d favp=%d", I.m_QuickSearchHit, I.m_FriendState, I.m_FriendNum, I.m_MaxClients, I.m_NumClients, I.m_MaxPlayers, I.m_NumPlayers, I.m_Flags, (int)I.m_ClientScoreKind, (int)I.m_Favorite, (int)I.m_FavoriteAllowPing);
	s += Fmt(" cid=%s cco=%s cty=%s loc=%d est=%d lat=%d rank=%d gt=%s", I.m_aCommunityId, I.m_aCommunityCountry, I.m_aCommunityType, I.m_Location, I.m_LatencyIsEstimated, I.m_Latency, (int)I.m_HasRank, I.m_aGameType);
	s += Fmt(" col=%08x,%08x,%08x,%08x", FloatBits(I.m_GametypeColor.r), FloatBits(I.m_GametypeColor.g), FloatBits(I.m_GametypeColor.b), FloatBits(I.m_GametypeColor.a));
	s += Fmt(" name=%s map=%s crc=%d size=%d ver=%s addr=%s nfp=%d login=%d clients=%d\n", I.m_aName, I.m_aMap, I.m_MapCrc, I.m_MapSize, I.m_aVersion, I.m_aAddress, I.m_NumFilteredPlayers, I.m_RequiresLogin, (int)I.m_vClients.size());
	for(const auto &C : I.m_vClients)
		s += DumpClient(C);
	return s;
}

class CLinesConfigManager : public IConfigManager
{
public:
	std::string m_Lines;
	void Init() override {}
	void Reset(const char *pScriptName) override {}
	void ResetGameSettings() override {}
	void SetReadOnly(const char *pScriptName, bool ReadOnly) override {}
	void SetGameSettingsReadOnly(bool ReadOnly) override {}
	bool Save() override { return true; }
	CConfig *Values() override { return &g_Config; }
	void RegisterCallback(SAVECALLBACKFUNC pfnFunc, void *pUserData) override {}
	void WriteLine(const char *pLine) override
	{
		m_Lines += pLine;
		m_Lines += "\n";
	}
	void StoreUnknownCommand(const char *pCommand) override {}
	void PossibleConfigVariables(const char *pStr, int FlagMask, POSSIBLECFGFUNC pfnCallback, void *pUserData) override {}
	const SConfigVariable *FindVariable(const char *pScriptName) const override { return nullptr; }
};

extern "C" {

// ---- config / environment

void cpp_engine_cfg_reset()
{
	mem_zero(&g_Config, sizeof(g_Config));
#define MACRO_CONFIG_INT(Name, ScriptName, Def, Min, Max, Flags, Desc) g_Config.m_##Name = Def;
#define MACRO_CONFIG_COL(Name, ScriptName, Def, Flags, Desc) g_Config.m_##Name = Def;
#define MACRO_CONFIG_STR(Name, ScriptName, Len, Def, Flags, Desc) str_copy(g_Config.m_##Name, Def, Len);
#include <engine/shared/config_variables.h>
#undef MACRO_CONFIG_INT
#undef MACRO_CONFIG_COL
#undef MACRO_CONFIG_STR
}

int cpp_engine_cfg_set(const char *pName, const char *pValue)
{
#define MACRO_CONFIG_INT(Name, ScriptName, Def, Min, Max, Flags, Desc) \
	if(str_comp(pName, #ScriptName) == 0) \
	{ \
		g_Config.m_##Name = str_toint(pValue); \
		return 1; \
	}
#define MACRO_CONFIG_COL(Name, ScriptName, Def, Flags, Desc) \
	if(str_comp(pName, #ScriptName) == 0) \
	{ \
		g_Config.m_##Name = str_toulong_base(pValue, 10); \
		return 1; \
	}
#define MACRO_CONFIG_STR(Name, ScriptName, Len, Def, Flags, Desc) \
	if(str_comp(pName, #ScriptName) == 0) \
	{ \
		str_copy(g_Config.m_##Name, pValue, Len); \
		return 1; \
	}
#include <engine/shared/config_variables.h>
#undef MACRO_CONFIG_INT
#undef MACRO_CONFIG_COL
#undef MACRO_CONFIG_STR
	return 0;
}

const char *cpp_engine_cfg_get_str(const char *pName)
{
#define MACRO_CONFIG_INT(Name, ScriptName, Def, Min, Max, Flags, Desc)
#define MACRO_CONFIG_COL(Name, ScriptName, Def, Flags, Desc)
#define MACRO_CONFIG_STR(Name, ScriptName, Len, Def, Flags, Desc) \
	if(str_comp(pName, #ScriptName) == 0) \
		return Ret(g_Config.m_##Name);
#include <engine/shared/config_variables.h>
#undef MACRO_CONFIG_INT
#undef MACRO_CONFIG_COL
#undef MACRO_CONFIG_STR
	return Ret("");
}

void cpp_engine_set_time(int64_t Now) { gs_EngineNow = Now; }
void cpp_engine_set_rand(uint64_t Seed) { gs_EngineRand = Seed; }
void cpp_engine_set_nettype(int Type) { gs_NetType = Type; }
const char *cpp_engine_take_sent()
{
	std::string s = gs_Sent;
	gs_Sent.clear();
	return Ret(s);
}
const char *cpp_engine_take_printed()
{
	std::string s = gs_Printed;
	gs_Printed.clear();
	return Ret(s);
}

// ---- json

const char *cpp_engine_json_parse(const char *pData, int Len, int Comments, int Raw)
{
	json_settings Settings{};
	if(Comments)
		Settings.settings = json_enable_comments;
	char aError[256] = "";
	json_value *pValue = Raw ? json_parse_ex(&Settings, pData, Len, aError) : JsonParseEx(&Settings, pData, Len, aError);
	std::string s;
	if(!pValue)
	{
		s = "ERR ";
		s += aError;
		return Ret(s);
	}
	s = "OK ";
	DumpJson(pValue, s);
	json_value_free(pValue);
	return Ret(s);
}

const char *cpp_engine_escape_json(int Size, const char *pStr)
{
	std::vector<char> Buf(Size);
	EscapeJson(Buf.data(), Size, pStr);
	return Ret(Buf.data());
}

// Ops: 0 begin object, 1 end object, 2 begin array, 3 end array,
// 4 attribute (string), 5 string value, 6 int value, 7 bool value, 8 null.
const char *cpp_engine_jsonwriter(const int *pOps, const int *pArgs, int Num, const char *const *ppStrs)
{
	CJsonStringWriter Writer;
	for(int i = 0; i < Num; i++)
	{
		switch(pOps[i])
		{
		case 0: Writer.BeginObject(); break;
		case 1: Writer.EndObject(); break;
		case 2: Writer.BeginArray(); break;
		case 3: Writer.EndArray(); break;
		case 4: Writer.WriteAttribute(ppStrs[i]); break;
		case 5: Writer.WriteStrValue(ppStrs[i]); break;
		case 6: Writer.WriteIntValue(pArgs[i]); break;
		case 7: Writer.WriteBoolValue(pArgs[i] != 0); break;
		case 8: Writer.WriteNullValue(); break;
		}
	}
	return Ret(Writer.GetOutputString());
}

// ---- serverinfo

const char *cpp_engine_serverinfo2(const char *pData, int Len)
{
	json_value *pJson = JsonParse(pData, Len);
	if(!pJson)
		return Ret("NOJSON");
	CServerInfo2 Info;
	bool Error = CServerInfo2::FromJson(&Info, pJson);
	std::string s;
	if(Error)
		s = "ERR";
	else
	{
		CServerInfo2 Copy = Info;
		s = Fmt("eq=%d ", Copy == Info) + DumpInfo(Info);
	}
	json_value_free(pJson);
	return Ret(s);
}

const char *cpp_engine_misc(const char *pStr)
{
	unsigned Crc = 0;
	bool CrcErr = ParseCrc(&Crc, pStr);
	int Loc = -5;
	bool LocErr = CServerInfo::ParseLocation(&Loc, pStr);
	ColorRGBA Col = CServerInfo::GametypeColor(pStr);
	return Ret(Fmt("crc=%d,%08x loc=%d,%d col=%08x,%08x,%08x,%08x hash=%u", CrcErr, CrcErr ? 0 : Crc, LocErr, Loc, FloatBits(Col.r), FloatBits(Col.g), FloatBits(Col.b), FloatBits(Col.a), str_quickhash(pStr)));
}

const char *cpp_engine_parse_servers(const char *pData, int Len)
{
	json_value *pJson = JsonParse(pData, Len);
	if(!pJson)
		return Ret("NOJSON");
	std::vector<CServerInfo> vServers;
	bool Error = CServerBrowserHttp::Parse(pJson, &vServers);
	json_value_free(pJson);
	if(Error)
		return Ret("ERR");
	std::string s = Fmt("n=%d\n", (int)vServers.size());
	for(const auto &Info : vServers)
		s += DumpInfo(Info);
	return Ret(s);
}

// ---- connless (bodies copied from engine/client/client.cpp and
// game/client/sixup_translate_connless.cpp, client state removed)

static CServerBrowser *gs_pBrowser = nullptr;

static int SavedServerInfoTypeShim(int Type)
{
	if(Type == SERVERINFO_EXTENDED_MORE)
		return SERVERINFO_EXTENDED;
	return Type;
}

// Returns the dump of the parsed info, or "" if dropped.
static std::string ShimProcessServerInfo(CServerBrowser &Browser, int RawType, NETADDR *pFrom, const void *pData, int DataSize)
{
	CServerBrowser::CServerEntry *pEntry = Browser.Find(*pFrom);

	CServerInfo Info = {0};
	int SavedType = SavedServerInfoTypeShim(RawType);
	if(SavedType == SERVERINFO_EXTENDED && pEntry && pEntry->m_GotInfo && SavedType == pEntry->m_Info.m_Type)
	{
		Info = pEntry->m_Info;
	}
	else
	{
		Info.m_NumAddresses = 1;
		Info.m_aAddresses[0] = *pFrom;
	}

	Info.m_Type = SavedType;

	net_addr_str(pFrom, Info.m_aAddress, sizeof(Info.m_aAddress), true);

	CUnpacker Up;
	Up.Reset(pData, DataSize);

#define GET_STRING(array) str_copy(array, Up.GetString(CUnpacker::SANITIZE_CC | CUnpacker::SKIP_START_WHITESPACES))
#define GET_INT(integer) (integer) = str_toint(Up.GetString())

	int Token;
	int PacketNo = 0; // Only used if SavedType == SERVERINFO_EXTENDED

	GET_INT(Token);
	if(RawType != SERVERINFO_EXTENDED_MORE)
	{
		GET_STRING(Info.m_aVersion);
		GET_STRING(Info.m_aName);
		GET_STRING(Info.m_aMap);

		if(SavedType == SERVERINFO_EXTENDED)
		{
			GET_INT(Info.m_MapCrc);
			GET_INT(Info.m_MapSize);
		}

		GET_STRING(Info.m_aGameType);
		GET_INT(Info.m_Flags);
		GET_INT(Info.m_NumPlayers);
		GET_INT(Info.m_MaxPlayers);
		GET_INT(Info.m_NumClients);
		GET_INT(Info.m_MaxClients);

		// don't add invalid info to the server browser list
		if(Info.m_NumClients < 0 || Info.m_MaxClients < 0 ||
			Info.m_NumPlayers < 0 || Info.m_MaxPlayers < 0 ||
			Info.m_NumPlayers > Info.m_NumClients || Info.m_MaxPlayers > Info.m_MaxClients)
		{
			return "";
		}

		Browser.UpdateServerCommunity(&Info);
		Browser.UpdateServerRank(&Info);

		switch(SavedType)
		{
		case SERVERINFO_VANILLA:
			if(Info.m_MaxPlayers > VANILLA_MAX_CLIENTS ||
				Info.m_MaxClients > VANILLA_MAX_CLIENTS)
			{
				return "";
			}
			break;
		case SERVERINFO_64_LEGACY:
			if(Info.m_MaxPlayers > MAX_CLIENTS ||
				Info.m_MaxClients > MAX_CLIENTS)
			{
				return "";
			}
			break;
		case SERVERINFO_EXTENDED:
			if(Info.m_NumPlayers > Info.m_NumClients)
				return "";
			break;
		default:
			dbg_assert_failed("unknown serverinfo type");
		}

		if(SavedType == SERVERINFO_EXTENDED)
			PacketNo = 0;
	}
	else
	{
		GET_INT(PacketNo);
		// 0 needs to be excluded because that's reserved for the main packet.
		if(PacketNo <= 0 || PacketNo >= 64)
			return "";
	}

	bool DuplicatedPacket = false;
	if(SavedType == SERVERINFO_EXTENDED)
	{
		Up.GetString(); // extra info, reserved

		uint64_t Flag = (uint64_t)1 << PacketNo;
		DuplicatedPacket = Info.m_ReceivedPackets & Flag;
		Info.m_ReceivedPackets |= Flag;
	}

	bool IgnoreError = false;
	for(int i = 0; i < MAX_CLIENTS && (int)Info.m_vClients.size() < MAX_CLIENTS && !Up.Error(); i++)
	{
		CServerInfo::CClient Client = {};
		GET_STRING(Client.m_aName);
		if(Up.Error())
		{
			// Packet end, no problem unless it happens during one
			// player info, so ignore the error.
			IgnoreError = true;
			break;
		}
		GET_STRING(Client.m_aClan);
		GET_INT(Client.m_Country);
		if(!in_range(Client.m_Country, CountryCode::MINIMUM, CountryCode::MAXIMUM))
		{
			Client.m_Country = CountryCode::DEFAULT;
		}
		GET_INT(Client.m_Score);
		GET_INT(Client.m_Player);
		if(SavedType == SERVERINFO_EXTENDED)
		{
			Up.GetString(); // extra info, reserved
		}
		if(!Up.Error())
		{
			if(SavedType == SERVERINFO_64_LEGACY)
			{
				uint64_t Flag = (uint64_t)1 << i;
				if(!(Info.m_ReceivedPackets & Flag))
				{
					Info.m_ReceivedPackets |= Flag;
					Info.m_vClients.push_back(Client);
				}
			}
			else
			{
				Info.m_vClients.push_back(Client);
			}
		}
	}

	str_clean_whitespaces(Info.m_aName);

	if(!Up.Error() || IgnoreError)
	{
		if(!DuplicatedPacket && (!pEntry || !pEntry->m_GotInfo || SavedType >= pEntry->m_Info.m_Type))
		{
			Browser.OnServerInfoUpdate(*pFrom, Token, &Info);
		}
		return Fmt("tok=%d dup=%d ", Token, DuplicatedPacket) + DumpInfo(Info);
	}
	return "";

#undef GET_STRING
#undef GET_INT
}

// PreprocessConnlessPacket7 body.
static bool ShimPreprocessConnlessPacket7(CNetChunk *pPacket)
{
	if(mem_comp(pPacket->m_pData, SERVERBROWSE_INFO, sizeof(SERVERBROWSE_INFO)) == 0)
	{
		CUnpacker Up;
		Up.Reset((unsigned char *)pPacket->m_pData + sizeof(SERVERBROWSE_INFO), pPacket->m_DataSize - sizeof(SERVERBROWSE_INFO));
		CServerInfo Info = {};

		auto GetString = [&Up](auto &Buf) {
			str_copy(Buf, Up.GetString(CUnpacker::SANITIZE_CC | CUnpacker::SKIP_START_WHITESPACES));
		};

		TOKEN Token = Up.GetInt();
		GetString(Info.m_aVersion);
		GetString(Info.m_aName);
		str_clean_whitespaces(Info.m_aName);

		Up.GetString(CUnpacker::SANITIZE_CC | CUnpacker::SKIP_START_WHITESPACES); // Hostname
		GetString(Info.m_aMap);
		GetString(Info.m_aGameType);
		Info.m_Flags = Up.GetInt();
		Up.GetInt(); // Server level
		Info.m_NumPlayers = Up.GetInt();
		Info.m_MaxPlayers = Up.GetInt();
		Info.m_NumClients = Up.GetInt();
		Info.m_MaxClients = Up.GetInt();

		Info.m_vClients.resize(std::clamp(Info.m_NumClients, 0, (int)SERVERINFO_MAX_CLIENTS));
		for(auto &Client : Info.m_vClients)
		{
			GetString(Client.m_aName);
			GetString(Client.m_aClan);
			Client.m_Country = Up.GetInt();
			if(!in_range(Client.m_Country, CountryCode::MINIMUM, CountryCode::MAXIMUM))
			{
				Client.m_Country = CountryCode::DEFAULT;
			}
			Client.m_Score = Up.GetInt();
			Client.m_Player = !(Up.GetInt() & 1);
		}

		const bool IsNotVanilla = Info.m_MaxPlayers > VANILLA_MAX_CLIENTS || Info.m_MaxClients > VANILLA_MAX_CLIENTS;
		CPacker Packer;
		Packer.Reset();

		auto PutInt = [&Packer](int Num) {
			char aBuf[16];
			str_format(aBuf, sizeof(aBuf), "%d", Num);
			Packer.AddString(aBuf);
		};

		if(!IsNotVanilla)
		{
			Token = Token & 0xff;
		}
		PutInt(Token);
		Packer.AddString(Info.m_aVersion);
		Packer.AddString(Info.m_aName);
		Packer.AddString(Info.m_aMap);

		if(IsNotVanilla)
		{
			PutInt(0); // map crc
			PutInt(0); // map size
		}

		Packer.AddString(Info.m_aGameType);

		PutInt(Info.m_Flags);
		PutInt(Info.m_NumPlayers);
		PutInt(Info.m_MaxPlayers);
		PutInt(Info.m_NumClients);
		PutInt(Info.m_MaxClients);

		if(IsNotVanilla)
		{
			Packer.AddString(""); // extra info, reserved
		}

		for(const auto &Client : Info.m_vClients)
		{
			Packer.AddString(Client.m_aName);
			Packer.AddString(Client.m_aClan);

			PutInt(Client.m_Country);
			PutInt(Client.m_Score);
			PutInt(Client.m_Player);

			if(IsNotVanilla)
			{
				Packer.AddString(""); // extra info, reserved
			}
		}

		if(Packer.Error() || SERVERBROWSE_SIZE + Packer.Size() > NET_MAX_CONNLESS_PAYLOAD)
		{
			return false;
		}

		if(IsNotVanilla)
		{
			mem_copy((unsigned char *)pPacket->m_pData, SERVERBROWSE_INFO_EXTENDED, sizeof(SERVERBROWSE_INFO_EXTENDED));
		}
		mem_copy((unsigned char *)pPacket->m_pData + SERVERBROWSE_SIZE, Packer.Data(), Packer.Size());
		pPacket->m_DataSize = SERVERBROWSE_SIZE + Packer.Size();
	}
	return true;
}

int cpp_engine_preprocess7(unsigned char *pData, int Size, int *pOutSize)
{
	static unsigned char s_aBuf[NET_MAX_PACKETSIZE + 64];
	mem_copy(s_aBuf, pData, Size);
	CNetChunk Packet = {};
	Packet.m_pData = s_aBuf;
	Packet.m_DataSize = Size;
	bool Ok = ShimPreprocessConnlessPacket7(&Packet);
	mem_copy(pData, s_aBuf, Packet.m_DataSize);
	*pOutSize = Packet.m_DataSize;
	return Ok;
}

// ProcessConnlessPacket + ProcessServerInfo against the shim browser.
const char *cpp_engine_connless(const unsigned char *pData, int Size, const NETADDR *pFrom)
{
	if(Size >= (int)sizeof(SERVERBROWSE_INFO))
	{
		int Type = -1;
		if(mem_comp(pData, SERVERBROWSE_INFO, sizeof(SERVERBROWSE_INFO)) == 0)
			Type = SERVERINFO_VANILLA;
		else if(mem_comp(pData, SERVERBROWSE_INFO_EXTENDED, sizeof(SERVERBROWSE_INFO_EXTENDED)) == 0)
			Type = SERVERINFO_EXTENDED;
		else if(mem_comp(pData, SERVERBROWSE_INFO_EXTENDED_MORE, sizeof(SERVERBROWSE_INFO_EXTENDED_MORE)) == 0)
			Type = SERVERINFO_EXTENDED_MORE;
		if(Type != -1)
		{
			NETADDR From = *pFrom;
			return Ret(Fmt("type=%d ", Type) + ShimProcessServerInfo(*gs_pBrowser, Type, &From, pData + sizeof(SERVERBROWSE_INFO), Size - sizeof(SERVERBROWSE_INFO)));
		}
	}
	return Ret("none");
}

// ---- friends

static CFriends *gs_pFriends = nullptr;

const char *cpp_engine_friends(int Op, const char *pName, const char *pClan, int Arg)
{
	if(!gs_pFriends)
		gs_pFriends = new CFriends();
	switch(Op)
	{
	case 0: gs_pFriends->AddFriend(pName, pClan); return Ret("");
	case 1: gs_pFriends->RemoveFriend(pName, pClan); return Ret("");
	case 2: return Ret(Fmt("%d", gs_pFriends->GetFriendState(pName, pClan)));
	case 3: return Ret(Fmt("%d", gs_pFriends->IsFriend(pName, pClan, Arg != 0)));
	case 4: gs_pFriends->RemoveFriend(Arg); return Ret("");
	case 5:
	{
		std::string s = Fmt("n=%d\n", gs_pFriends->NumFriends());
		for(int i = 0; i < gs_pFriends->NumFriends(); i++)
			s += Fmt("%s|%s|%u|%u\n", gs_pFriends->GetFriend(i)->m_aName, gs_pFriends->GetFriend(i)->m_aClan, gs_pFriends->GetFriend(i)->m_NameHash, gs_pFriends->GetFriend(i)->m_ClanHash);
		return Ret(s);
	}
	case 6:
	{
		CLinesConfigManager Mgr;
		gs_pFriends->m_Foes = Arg;
		CFriends::ConfigSaveCallback(&Mgr, gs_pFriends);
		return Ret(Mgr.m_Lines);
	}
	case 7:
		delete gs_pFriends;
		gs_pFriends = new CFriends();
		return Ret("");
	}
	return Ret("");
}

// ---- favorites

static std::unique_ptr<IFavorites> gs_pFavorites;

const char *cpp_engine_favorites(int Op, const NETADDR *pAddrs, int Num, int Arg)
{
	if(!gs_pFavorites)
		gs_pFavorites = CreateFavorites();
	switch(Op)
	{
	case 0: gs_pFavorites->Add(pAddrs, Num); return Ret("");
	case 1: gs_pFavorites->Remove(pAddrs, Num); return Ret("");
	case 2: gs_pFavorites->AllowPing(pAddrs, Num, Arg != 0); return Ret("");
	case 3: return Ret(Fmt("%d,%d", (int)gs_pFavorites->IsFavorite(pAddrs, Num), (int)gs_pFavorites->IsPingAllowed(pAddrs, Num)));
	case 4:
	{
		const IFavorites::CEntry *pEntries;
		int NumEntries;
		gs_pFavorites->AllEntries(&pEntries, &NumEntries);
		std::string s;
		for(int i = 0; i < NumEntries; i++)
		{
			s += Fmt("%d:", pEntries[i].m_AllowPing);
			for(int j = 0; j < pEntries[i].m_NumAddrs; j++)
			{
				char aAddr[NETADDR_URL_MAXSTRSIZE];
				net_addr_url_str(&pEntries[i].m_aAddrs[j], aAddr, sizeof(aAddr), true);
				s += aAddr;
				s += ",";
			}
			s += "\n";
		}
		CLinesConfigManager Mgr;
		IFavorites::ConfigSaveCallback(&Mgr, gs_pFavorites.get());
		return Ret(s + "--\n" + Mgr.m_Lines);
	}
	case 5:
		gs_pFavorites = CreateFavorites();
		if(gs_pBrowser)
			gs_pBrowser->m_pFavorites = gs_pFavorites.get();
		return Ret("");
	}
	return Ret("");
}

// ---- storage

static IStorage *gs_pStorage = nullptr;

int cpp_engine_storage_create(int Type, const char *pArgv0, const char *pTempDir)
{
	delete gs_pStorage;
	const char *apArgs[] = {pArgv0};
	if(Type == 3)
		gs_pStorage = CreateTempStorage(pTempDir, 1, apArgs).release();
	else if(Type == 4)
		gs_pStorage = CreateLocalStorage().release();
	else
		gs_pStorage = CreateStorage((IStorage::EInitializationType)Type, 1, apArgs);
	return gs_pStorage != nullptr;
}

static int ListCallback(const char *pName, int IsDir, int Type, void *pUser)
{
	std::vector<std::string> *pList = (std::vector<std::string> *)pUser;
	pList->push_back(Fmt("%s:%d:%d", pName, IsDir, Type));
	return 0;
}

static int ListInfoCallback(const CFsFileInfo *pInfo, int IsDir, int Type, void *pUser)
{
	std::vector<std::string> *pList = (std::vector<std::string> *)pUser;
	pList->push_back(Fmt("%s:%d:%d:%lld", pInfo->m_pName, IsDir, Type, (long long)pInfo->m_TimeModified));
	return 0;
}

// Op: 0 num paths, 1 complete path, 2 file exists, 3 folder exists,
// 4 read file, 5 read file str, 6 find file, 7 find files, 8 list
// directory (sorted), 9 list directory info (sorted), 10 open file
// (path), 11 create folder, 12 remove file, 13 rename file (Arg2),
// 14 hashes, 15 remove folder, 16 binary path, 17 tmp path suffix.
const char *cpp_engine_storage(int Op, int Type, const char *pPath, const char *pArg2)
{
	IStorage *p = gs_pStorage;
	switch(Op)
	{
	case 0: return Ret(Fmt("%d", p->NumPaths()));
	case 1:
	{
		char aBuf[IO_MAX_PATH_LENGTH];
		p->GetCompletePath(Type, pPath, aBuf, sizeof(aBuf));
		return Ret(aBuf);
	}
	case 2: return Ret(Fmt("%d", p->FileExists(pPath, Type)));
	case 3: return Ret(Fmt("%d", p->FolderExists(pPath, Type)));
	case 4:
	{
		void *pBuf;
		unsigned Len;
		if(!p->ReadFile(pPath, Type, &pBuf, &Len))
			return Ret("FAIL");
		std::string s = "OK " + Hex(pBuf, Len);
		free(pBuf);
		return Ret(s);
	}
	case 5:
	{
		char *pStr = p->ReadFileStr(pPath, Type);
		if(!pStr)
			return Ret("FAIL");
		std::string s = "OK " + Hex(pStr, str_length(pStr));
		free(pStr);
		return Ret(s);
	}
	case 6:
	{
		char aBuf[IO_MAX_PATH_LENGTH];
		bool Found = p->FindFile(pPath, pArg2, Type, aBuf, sizeof(aBuf));
		return Ret(Fmt("%d %s", Found, aBuf));
	}
	case 7:
	{
		std::set<std::string> Entries;
		size_t n = p->FindFiles(pPath, pArg2, Type, &Entries);
		std::string s = Fmt("%d", (int)n);
		for(const auto &e : Entries)
			s += " " + e;
		return Ret(s);
	}
	case 8:
	case 9:
	{
		std::vector<std::string> List;
		if(Op == 8)
			p->ListDirectory(Type, pPath, ListCallback, &List);
		else
			p->ListDirectoryInfo(Type, pPath, ListInfoCallback, &List);
		std::sort(List.begin(), List.end());
		std::string s;
		for(const auto &e : List)
			s += e + "\n";
		return Ret(s);
	}
	case 10:
	{
		char aBuf[IO_MAX_PATH_LENGTH];
		IOHANDLE File = p->OpenFile(pPath, IOFLAG_READ, Type, aBuf, sizeof(aBuf));
		if(File)
			io_close(File);
		return Ret(Fmt("%d %s", File != nullptr, File ? aBuf : ""));
	}
	case 11: return Ret(Fmt("%d", p->CreateFolder(pPath, Type)));
	case 12: return Ret(Fmt("%d", p->RemoveFile(pPath, Type)));
	case 13: return Ret(Fmt("%d", p->RenameFile(pPath, pArg2, Type)));
	case 14:
	{
		SHA256_DIGEST Sha;
		unsigned Crc;
		if(!p->CalculateHashes(pPath, Type, &Sha, &Crc))
			return Ret("FAIL");
		return Ret(Hex(Sha.data, sizeof(Sha.data)) + Fmt(" %08x", Crc));
	}
	case 15: return Ret(Fmt("%d", p->RemoveFolder(pPath, Type)));
	case 16:
	{
		char aBuf[IO_MAX_PATH_LENGTH];
		p->GetBinaryPath(pPath, aBuf, sizeof(aBuf));
		return Ret(aBuf);
	}
	case 17:
	{
		char aBuf[IO_MAX_PATH_LENGTH];
		IStorage::FormatTmpPath(aBuf, sizeof(aBuf), pPath);
		return Ret(aBuf);
	}
	}
	return Ret("");
}

// ---- server browser

static CFakeHttp *gs_pFakeHttp = nullptr;
static CFriends *gs_pBrowserFriends = nullptr;

void cpp_engine_browser_new()
{
	if(gs_pBrowser)
	{
		delete gs_pBrowser;
		gs_pBrowser = nullptr;
	}
	if(!gs_pBrowserFriends)
		gs_pBrowserFriends = new CFriends();
	gs_pBrowser = new CServerBrowser();
	gs_pFakeHttp = new CFakeHttp();
	gs_pBrowser->m_pHttp = gs_pFakeHttp;
	gs_pBrowser->m_pPingCache = new CFakePingCache();
	gs_pBrowser->m_pFriends = gs_pBrowserFriends;
	if(!gs_pFavorites)
		gs_pFavorites = CreateFavorites();
	gs_pBrowser->m_pFavorites = gs_pFavorites.get();
	gs_pBrowser->m_pStorage = gs_pStorage;
}

// The browser's friend list (shared with nothing else).
void cpp_engine_browser_friend(const char *pName, const char *pClan)
{
	if(!gs_pBrowserFriends)
		gs_pBrowserFriends = new CFriends();
	gs_pBrowserFriends->AddFriend(pName, pClan);
}

int cpp_engine_browser_set_servers(const char *pData, int Len)
{
	json_value *pJson = JsonParse(pData, Len);
	if(!pJson)
		return 0;
	std::vector<CServerInfo> vServers;
	bool Error = CServerBrowserHttp::Parse(pJson, &vServers);
	json_value_free(pJson);
	if(Error)
		return 0;
	gs_pFakeHttp->m_vServers = vServers;
	return 1;
}

void cpp_engine_browser_http_state(int Refreshing, int Error, const char *pBestUrl)
{
	static char s_aUrl[256];
	gs_pFakeHttp->m_Refreshing = Refreshing;
	gs_pFakeHttp->m_Error = Error;
	if(pBestUrl)
	{
		str_copy(s_aUrl, pBestUrl);
		gs_pFakeHttp->m_pBestUrl = s_aUrl;
	}
	else
		gs_pFakeHttp->m_pBestUrl = nullptr;
}

void cpp_engine_browser_load_info()
{
	gs_pBrowser->LoadDDNetInfo();
}

// Op: 0 refresh(type, force), 1 update, 2 sort, 3 set current server ping
// (addr, ping), 4 community cache update(force), 5 queue request(index),
// 6 leak ip, 7 request current server with random token, 8 set request
// time (index, time), 9 request resort, 10 validate serverlist type.
const char *cpp_engine_browser_op(int Op, int A, int B, const NETADDR *pAddr)
{
	CServerBrowser *p = gs_pBrowser;
	switch(Op)
	{
	case 0: p->Refresh(A, B != 0); break;
	case 1: p->Update(); break;
	case 2: p->Sort(); break;
	case 3: p->SetCurrentServerPing(*pAddr, A); break;
	case 4: p->CommunityCache().Update(A != 0); break;
	case 5:
		if(A >= 0 && A < (int)p->m_vpServerlist.size())
			p->QueueRequest(p->m_vpServerlist[A]);
		break;
	case 6: p->Con_LeakIpAddress(nullptr, p); break;
	case 7:
	{
		int Basic, Token;
		p->RequestCurrentServerWithRandomToken(*pAddr, &Basic, &Token);
		return Ret(Fmt("%d %d", Basic, Token));
	}
	case 8:
		if(A >= 0 && A < (int)p->m_vpServerlist.size())
			p->m_vpServerlist[A]->m_RequestTime = gs_EngineNow - B;
		break;
	case 9: p->RequestResort(); break;
	case 10: p->ValidateServerlistType(); break;
	case 11: return Ret(Fmt("%d", p->GenerateToken(*pAddr)));
	}
	return Ret("");
}

// Filter op: list 0 favorites, 1 excluded communities, 2 countries, 3 types;
// action 0 add, 1 remove, 2 add(community, name), 3 remove(community, name),
// 4 clear, 5 filtered, 6 empty.
const char *cpp_engine_browser_filter(int List, int Action, const char *pA, const char *pB)
{
	CServerBrowser *p = gs_pBrowser;
	IFilterList *pList = List == 0 ? (IFilterList *)&p->m_FavoriteCommunitiesFilter : List == 1 ? (IFilterList *)&p->m_CommunitiesFilter : List == 2 ? (IFilterList *)&p->m_CountriesFilter : (IFilterList *)&p->m_TypesFilter;
	switch(Action)
	{
	case 0: pList->Add(pA); break;
	case 1: pList->Remove(pA); break;
	case 2:
		if(List == 2)
			p->m_CountriesFilter.Add(pA, pB);
		else if(List == 3)
			p->m_TypesFilter.Add(pA, pB);
		break;
	case 3:
		if(List == 2)
			p->m_CountriesFilter.Remove(pA, pB);
		else if(List == 3)
			p->m_TypesFilter.Remove(pA, pB);
		break;
	case 4: pList->Clear(); break;
	case 5: return Ret(Fmt("%d", pList->Filtered(pA)));
	case 6: return Ret(Fmt("%d", pList->Empty()));
	}
	return Ret("");
}

const char *cpp_engine_browser_dump(int Full)
{
	CServerBrowser *p = gs_pBrowser;
	std::string s = Fmt("type=%d n=%d sorted=%d players=%d refreshing=%d getting=%d error=%d progress=%d reqs=%d maxreq=%d\n", p->GetCurrentType(), p->NumServers(), p->NumSortedServers(), p->NumSortedPlayers(), p->IsRefreshing(), p->IsGettingServerlist(), p->IsServerlistError(), p->LoadingProgression(), p->m_NumRequests, p->m_CurrentMaxRequests);
	s += "order=";
	for(int i = 0; i < p->NumSortedServers(); i++)
		s += Fmt("%d,", p->m_vSortedServerlist[i]);
	s += "\ncommunities=";
	for(const auto &C : p->Communities())
		s += Fmt("%s/%d/%d/%d/%d,", C.Id(), C.NumPlayers(), (int)C.Countries().size(), (int)C.Types().size(), C.HasRanks());
	s += "\ncache=";
	for(const auto *pC : p->CommunityCache().SelectedCommunities())
		s += Fmt("%s,", pC->Id());
	s += " countries=";
	for(const auto *pC : p->CommunityCache().SelectableCountries())
		s += Fmt("%s/%d,", pC->Name(), pC->FlagId());
	s += " types=";
	for(const auto *pT : p->CommunityCache().SelectableTypes())
		s += Fmt("%s,", pT->Name());
	s += Fmt(" ranks=%d avail=%d key=%s hash=%u\n", p->CommunityCache().AnyRanksAvailable(), p->CommunityCache().CountriesTypesFilterAvailable(), p->CommunityCache().CountryTypeFilterKey(), p->CurrentCommunitiesHash());
	const char *pTutorial = p->GetTutorialServer();
	s += Fmt("tutorial=%s\n", pTutorial ? pTutorial : "(null)");
	CLinesConfigManager Mgr;
	CServerBrowser::ConfigSaveCallback(&Mgr, p);
	s += Mgr.m_Lines;
	s += "reqlist=";
	for(CServerBrowser::CServerEntry *pE = p->m_pFirstReqServer; pE; pE = pE->m_pNextReq)
		s += Fmt("%d/%lld,", pE->m_Info.m_ServerIndex, (long long)pE->m_RequestTime);
	s += "\n";
	if(Full)
	{
		for(int i = 0; i < p->NumServers(); i++)
			s += Fmt("got=%d ign=%d ", p->m_vpServerlist[i]->m_GotInfo, p->m_vpServerlist[i]->m_RequestIgnoreInfo) + DumpInfo(*p->Get(i));
	}
	return Ret(s);
}

} // extern "C"
