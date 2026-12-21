// C ABI around the original CConsole / CConfigManager for the differential
// tests in crates/console/tests/parity.rs. Every observable effect (callback
// invocations with their parsed arguments, log output, command list state)
// is appended to one trace string that the Rust side reproduces.
#include <base/color.h>
#include <base/dbg.h>
#include <base/io.h>
#include <base/log.h>
#include <base/logger.h>
#include <base/str.h>

#include <engine/kernel.h>
#include <engine/storage.h>

#include <cstdio>
#include <cstring>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <vector>

#include <base/detect.h>
#include <engine/config.h>
#include <engine/console.h>
#include <engine/shared/memheap.h>
#include <engine/shared/protocol.h>
// Open up CConsole/CConfigManager internals for inspection only.
#define class struct
#define private public
#define protected public
#include <engine/shared/config.h>
#include <engine/shared/console.h>
#undef class
#undef private
#undef protected

static std::string g_Trace;

static void Tr(const std::string &s)
{
	g_Trace += s;
	g_Trace += '\n';
}

class CTraceLogger : public ILogger
{
public:
	void Log(const CLogMessage *pMessage) override
	{
		char aBuf[64];
		std::string s = "LOG ";
		s += "EWIDT"[pMessage->m_Level];
		if(pMessage->m_HaveColor)
		{
			str_format(aBuf, sizeof(aBuf), " #%02x%02x%02x", pMessage->m_Color.r, pMessage->m_Color.g, pMessage->m_Color.b);
			s += aBuf;
		}
		s += " [";
		s += pMessage->m_aSystem;
		s += "] ";
		s += pMessage->m_aLine + pMessage->m_LineMessageOffset;
		Tr(s);
	}
};

// ---------------------------------------------------------------- storage

static std::map<std::string, std::string> g_Files;

class CFakeStorage : public IStorage
{
public:
	int NumPaths() const override { return 1; }
	void ListDirectory(int Type, const char *pPath, FS_LISTDIR_CALLBACK pfnCallback, void *pUser) override {}
	void ListDirectoryInfo(int Type, const char *pPath, FS_LISTDIR_CALLBACK_FILEINFO pfnCallback, void *pUser) override {}
	IOHANDLE OpenFile(const char *pFilename, int Flags, int Type, char *pBuffer = nullptr, int BufferSize = 0) override
	{
		char aBuf[64];
		str_format(aBuf, sizeof(aBuf), " type=%d", Type);
		Tr(std::string("OPEN ") + pFilename + aBuf);
		auto it = g_Files.find(pFilename);
		if(it == g_Files.end())
			return nullptr;
		// io_open needs a real file; spill to a temp file
		char aPath[256];
		str_format(aPath, sizeof(aPath), "/tmp/renet_console_parity_%d.cfg", (int)getpid());
		IOHANDLE W = io_open(aPath, IOFLAG_WRITE);
		io_write(W, it->second.data(), it->second.size());
		io_close(W);
		return io_open(aPath, IOFLAG_READ);
	}
	bool FileExists(const char *pFilename, int Type) override { return g_Files.count(pFilename); }
	bool FolderExists(const char *pFilename, int Type) override { return false; }
	bool ReadFile(const char *pFilename, int Type, void **ppResult, unsigned *pResultLen) override { return false; }
	char *ReadFileStr(const char *pFilename, int Type) override { return nullptr; }
	bool RetrieveTimes(const char *pFilename, int Type, time_t *pCreated, time_t *pModified) override { return false; }
	bool CalculateHashes(const char *pFilename, int Type, SHA256_DIGEST *pSha256, unsigned *pCrc = nullptr) override { return false; }
	bool FindFile(const char *pFilename, const char *pPath, int Type, char *pBuffer, int BufferSize) override { return false; }
	size_t FindFiles(const char *pFilename, const char *pPath, int Type, std::set<std::string> *pEntries) override { return 0; }
	bool RemoveFile(const char *pFilename, int Type) override { return false; }
	bool RemoveFolder(const char *pFilename, int Type) override { return false; }
	bool RenameFile(const char *pOldFilename, const char *pNewFilename, int Type) override { return false; }
	bool CreateFolder(const char *pFoldername, int Type) override { return false; }
	void GetCompletePath(int Type, const char *pDir, char *pBuffer, unsigned BufferSize) override {}
	bool RemoveBinaryFile(const char *pFilename) override { return false; }
	bool RenameBinaryFile(const char *pOldFilename, const char *pNewFilename) override { return false; }
	const char *GetBinaryPath(const char *pFilename, char *pBuffer, unsigned BufferSize) override { return ""; }
	const char *GetBinaryPathAbsolute(const char *pFilename, char *pBuffer, unsigned BufferSize) override { return ""; }
};

const char *IStorage::FormatTmpPath(char *aBuf, unsigned BufSize, const char *pPath)
{
	str_format(aBuf, BufSize, "%s.0.tmp", pPath);
	return aBuf;
}

// ---------------------------------------------------------------- console

struct SHandle
{
	IKernel *m_pKernel;
	CConsole *m_pConsole;
	CConfigManager *m_pConfig = nullptr;
};

struct SCmdUser
{
	SHandle *m_pHandle;
	std::string m_Name;
	int m_Behaviour;
};

struct SChainUser
{
	std::string m_Tag;
};

static std::vector<std::unique_ptr<SCmdUser>> g_vUsers;
static std::vector<std::unique_ptr<SChainUser>> g_vChainUsers;

static std::string Hex(unsigned v)
{
	char aBuf[16];
	str_format(aBuf, sizeof(aBuf), "%08x", v);
	return aBuf;
}

static void RecordResult(const char *pWhat, const std::string &Name, IConsole::IResult *pResult)
{
	CConsole::CResult *p = static_cast<CConsole::CResult *>(pResult);
	char aBuf[128];
	std::string s = std::string(pWhat) + " " + Name;
	str_format(aBuf, sizeof(aBuf), " n=%d client=%d cmd=", pResult->NumArguments(), pResult->m_ClientId);
	s += aBuf;
	s += p->m_pCommand;
	for(int i = 0; i < pResult->NumArguments(); i++)
	{
		float f = pResult->GetFloat(i);
		unsigned fb;
		memcpy(&fb, &f, 4);
		ColorHSLA c = pResult->GetColor(i, 0.0f);
		ColorHSLA cl = pResult->GetColor(i, ColorHSLA::DARKEST_LGT);
		str_format(aBuf, sizeof(aBuf), "|i=%d f=%08x c=%08x cl=%08x s=", pResult->GetInteger(i), fb, c.Pack(true), cl.Pack(ColorHSLA::DARKEST_LGT, true));
		s += aBuf;
		s += pResult->GetString(i);
	}
	s += " v=";
	for(unsigned v = 0; v < p->m_vVictims.size(); v++)
	{
		str_format(aBuf, sizeof(aBuf), "%d,", p->GetVictim(v));
		s += aBuf;
	}
	Tr(s);
}

static void TestCallback(IConsole::IResult *pResult, void *pUser)
{
	SCmdUser *pU = static_cast<SCmdUser *>(pUser);
	RecordResult("CB", pU->m_Name, pResult);
	CConsole *pC = pU->m_pHandle->m_pConsole;
	switch(pU->m_Behaviour)
	{
	case 1: // run the argument as a line
		pC->ExecuteLine(pResult->GetString(0), pResult->m_ClientId);
		break;
	case 2: // register a temp command named by the argument
		pC->RegisterTemp(pResult->GetString(0), "?r", CFGFLAG_ECON, "tmp");
		break;
	case 3:
		pC->DeregisterTemp(pResult->GetString(0));
		break;
	case 4:
		pC->DeregisterTempAll();
		break;
	case 5:
		pC->StoreCommands(pResult->GetInteger(0) != 0);
		break;
	}
}

static void TestChain(IConsole::IResult *pResult, void *pUserData, IConsole::FCommandCallback pfnCallback, void *pCallbackUserData)
{
	SChainUser *pU = static_cast<SChainUser *>(pUserData);
	Tr("CHAIN " + pU->m_Tag + " before");
	pfnCallback(pResult, pCallbackUserData);
	Tr("CHAIN " + pU->m_Tag + " after");
}

static std::optional<std::vector<int>> Victims(int ClientId, const char *pVictim, void *pUser)
{
	if(!str_comp(pVictim, "me"))
		return std::vector<int>{ClientId >= 0 ? ClientId : 0};
	if(!str_comp(pVictim, "all"))
		return std::vector<int>{0, 1, 2};
	if(!str_comp(pVictim, "pair"))
		return std::vector<int>{5, 6};
	if(!str_comp(pVictim, "nobody"))
		return std::vector<int>{};
	return std::nullopt;
}

static bool UnknownCb(const char *pCommand, void *pUser)
{
	Tr(std::string("UNKNOWN ") + pCommand);
	return str_startswith(pCommand, "handled") != nullptr;
}

static bool CanUse(int ClientId, const IConsole::ICommandInfo *pCommand, void *pUser)
{
	return ClientId % 2 == 0 || pCommand->GetAccessLevel() == IConsole::EAccessLevel::USER;
}

static void TeeHist(int ClientId, int FlagMask, const char *pCmd, IConsole::IResult *pResult, void *pUser)
{
	char aBuf[64];
	str_format(aBuf, sizeof(aBuf), "TH %d %d %s", ClientId, FlagMask, pCmd);
	Tr(aBuf);
}

static CTraceLogger *g_pLogger = nullptr;

extern "C" {

void *cpp_console_new(int FlagMask, int Callbacks)
{
	if(!g_pLogger)
	{
		g_pLogger = new CTraceLogger;
		log_set_global_logger(g_pLogger);
	}
	SHandle *h = new SHandle;
	h->m_pKernel = IKernel::Create();
	h->m_pConsole = new CConsole(FlagMask);
	h->m_pKernel->RegisterInterface<IConsole>(h->m_pConsole);
	h->m_pKernel->RegisterInterface<IStorage>(new CFakeStorage);
	h->m_pConsole->Init();
	if(Callbacks & 1)
		h->m_pConsole->SetGetVictimsCommandCallback(Victims, nullptr);
	if(Callbacks & 2)
		h->m_pConsole->SetUnknownCommandCallback(UnknownCb, nullptr);
	if(Callbacks & 4)
		h->m_pConsole->SetCanUseCommandCallback(CanUse, nullptr);
	if(Callbacks & 8)
		h->m_pConsole->SetTeeHistorianCommandCallback(TeeHist, nullptr);
	return h;
}

void cpp_console_free(void *p)
{
	// Leak on purpose: CKernel destroys interfaces and g_Config is global.
}

void cpp_console_config_init(void *p)
{
	SHandle *h = (SHandle *)p;
	h->m_pConfig = new CConfigManager;
	h->m_pKernel->RegisterInterface<IConfigManager>(h->m_pConfig);
	h->m_pConfig->Init();
}

void cpp_console_register(void *p, const char *pName, const char *pParams, int Flags, const char *pHelp, int Behaviour)
{
	SHandle *h = (SHandle *)p;
	g_vUsers.push_back(std::make_unique<SCmdUser>(SCmdUser{h, pName, Behaviour}));
	// names/params must outlive the console
	h->m_pConsole->Register(strdup(pName), strdup(pParams), Flags, TestCallback, g_vUsers.back().get(), strdup(pHelp));
}

void cpp_console_register_temp(void *p, const char *pName, const char *pParams, int Flags, const char *pHelp)
{
	((SHandle *)p)->m_pConsole->RegisterTemp(pName, pParams, Flags, pHelp);
}

void cpp_console_deregister_temp(void *p, const char *pName) { ((SHandle *)p)->m_pConsole->DeregisterTemp(pName); }
void cpp_console_deregister_temp_all(void *p) { ((SHandle *)p)->m_pConsole->DeregisterTempAll(); }

void cpp_console_chain(void *p, const char *pName, const char *pTag)
{
	g_vChainUsers.push_back(std::make_unique<SChainUser>(SChainUser{pTag}));
	((SHandle *)p)->m_pConsole->Chain(pName, TestChain, g_vChainUsers.back().get());
}

void cpp_console_store(void *p, int Store) { ((SHandle *)p)->m_pConsole->StoreCommands(Store != 0); }
void cpp_console_set_flag_mask(void *p, int Mask) { ((SHandle *)p)->m_pConsole->SetFlagMask(Mask); }

void cpp_console_exec(void *p, const char *pLine, int ClientId, int Semicolons)
{
	((SHandle *)p)->m_pConsole->ExecuteLine(pLine, ClientId, Semicolons != 0);
}

void cpp_console_exec_stroked(void *p, int Stroke, const char *pLine, int ClientId, int Semicolons)
{
	((SHandle *)p)->m_pConsole->ExecuteLineStroked(Stroke != 0, pLine, ClientId, Semicolons != 0);
}

void cpp_console_exec_flag(void *p, const char *pLine, int FlagMask, int ClientId)
{
	((SHandle *)p)->m_pConsole->ExecuteLineFlag(pLine, FlagMask, ClientId);
}

int cpp_console_exec_file(void *p, const char *pFile, int ClientId, int LogFailure, int Type)
{
	return ((SHandle *)p)->m_pConsole->ExecuteFile(pFile, ClientId, LogFailure != 0, Type);
}

void cpp_console_parse_arguments(void *p, int Num, const char **ppArgs)
{
	((SHandle *)p)->m_pConsole->ParseArguments(Num, ppArgs);
}

int cpp_console_line_is_valid(void *p, const char *pLine) { return ((SHandle *)p)->m_pConsole->LineIsValid(pLine); }
int cpp_console_cheated(void *p) { return ((SHandle *)p)->m_pConsole->Cheated(); }

static void PossibleCb(int Index, const char *pCmd, void *pUser)
{
	char aBuf[32];
	str_format(aBuf, sizeof(aBuf), "POSSIBLE %d ", Index);
	Tr(aBuf + std::string(pCmd));
}

int cpp_console_possible(void *p, const char *pStr, int FlagMask, int Temp)
{
	return ((SHandle *)p)->m_pConsole->PossibleCommands(pStr, FlagMask, Temp != 0, PossibleCb, nullptr);
}

void cpp_console_dump_list(void *p)
{
	CConsole *c = ((SHandle *)p)->m_pConsole;
	for(CConsole::CCommand *pCmd = c->m_pFirstCommand; pCmd; pCmd = pCmd->Next())
	{
		char aBuf[64];
		str_format(aBuf, sizeof(aBuf), " flags=%d temp=%d access=%d", pCmd->m_Flags, pCmd->m_Temp, pCmd->m_Temp ? -1 : (int)pCmd->GetAccessLevel()); // temp: uninitialised upstream
		Tr(std::string("LIST ") + pCmd->m_pName + "|" + pCmd->m_pParams + "|" + pCmd->m_pHelp + aBuf);
	}
}

void cpp_console_file_add(const char *pName, const char *pData, int Len) { g_Files[pName] = std::string(pData, Len); }
void cpp_console_files_clear() { g_Files.clear(); }

// config dumps: every variable serialised, in registration order
void cpp_config_dump(void *p, int Human)
{
	CConfigManager *m = ((SHandle *)p)->m_pConfig;
	char aBuf[2048];
	for(SConfigVariable *pVar : m->m_vpAllVariables)
	{
		if(Human)
			pVar->SerializeHumanReadable(aBuf, sizeof(aBuf));
		else
			pVar->Serialize(aBuf, sizeof(aBuf));
		Tr(std::string("VAR ") + aBuf + (pVar->IsDefault() ? " (default)" : ""));
	}
}

void cpp_config_reset_game(void *p) { ((SHandle *)p)->m_pConfig->ResetGameSettings(); }
void cpp_config_set_read_only(void *p, const char *pName, int Ro) { ((SHandle *)p)->m_pConfig->SetReadOnly(pName, Ro != 0); }
void cpp_config_game_read_only(void *p, int Ro) { ((SHandle *)p)->m_pConfig->SetGameSettingsReadOnly(Ro != 0); }
void cpp_config_store_unknown(void *p, const char *pCmd) { ((SHandle *)p)->m_pConfig->StoreUnknownCommand(pCmd); }

static void PossibleVarCb(const SConfigVariable *pVar, void *pUser) { Tr(std::string("PVAR ") + pVar->m_pScriptName); }
void cpp_config_possible(void *p, const char *pStr, int FlagMask) { ((SHandle *)p)->m_pConfig->PossibleConfigVariables(pStr, FlagMask, PossibleVarCb, nullptr); }

const char *cpp_trace() { return g_Trace.c_str(); }
void cpp_trace_clear() { g_Trace.clear(); }

// helpers for direct function parity
int cpp_str_toint(const char *s, int *out) { return str_toint(s, out); }
int cpp_str_tofloat(const char *s, float *out) { return str_tofloat(s, out); }
int cpp_color_parse(const char *s, float Darkest, float *out)
{
	auto c = CConsole::ColorParse(s, Darkest);
	if(!c)
		return 0;
	out[0] = c->h;
	out[1] = c->s;
	out[2] = c->l;
	out[3] = c->a;
	return 1;
}
}

// ---------------------------------------------------------------- binds
// CBinds needs the whole game client, so its pure functions are copied
// verbatim from game/client/components/binds.cpp and engine/client/input.cpp.
#include <engine/client/keyboard.h>
#include <engine/keys.h>

namespace KeyModifierCopy
{
inline constexpr int32_t NONE = 0;
inline constexpr int32_t CTRL = 1;
inline constexpr int32_t ALT = 2;
inline constexpr int32_t SHIFT = 3;
inline constexpr int32_t GUI = 4;
inline constexpr int32_t COUNT = 5;
};
namespace KeyModifier = KeyModifierCopy;

static int FindKeyByNameCopy(const char *pKeyName)
{
	if(pKeyName[0] == '&')
	{
		int Key = str_toint(pKeyName + 1);
		if(Key > KEY_FIRST && Key < KEY_LAST)
			return Key;
	}
	for(int Key = KEY_FIRST; Key < KEY_LAST; Key++)
	{
		if(str_comp_nocase(pKeyName, KeyName(Key)) == 0)
			return Key;
	}
	return KEY_UNKNOWN;
}

extern "C" void cpp_binds_get_bind_slot(const char *pBindString, int *pKey, int *pMask)
{
	*pKey = KEY_UNKNOWN;
	*pMask = KeyModifier::NONE;
	int ModifierMask = KeyModifier::NONE;
	char aMod[32];
	aMod[0] = '\0';
	const char *pKey2 = str_next_token(pBindString, "+", aMod, sizeof(aMod));
	while(aMod[0] && *(pKey2))
	{
		if(!str_comp_nocase(aMod, "shift"))
			ModifierMask |= (1 << KeyModifier::SHIFT);
		else if(!str_comp_nocase(aMod, "ctrl"))
			ModifierMask |= (1 << KeyModifier::CTRL);
		else if(!str_comp_nocase(aMod, "alt"))
			ModifierMask |= (1 << KeyModifier::ALT);
		else if(!str_comp_nocase(aMod, "gui"))
			ModifierMask |= (1 << KeyModifier::GUI);
		else
			return;

		if(str_find(pKey2 + 1, "+"))
		{
			pKey2 = str_next_token(pKey2 + 1, "+", aMod, sizeof(aMod));
			if(pKey2 == nullptr)
				return;
		}
		else
			break;
	}
	int Key = FindKeyByNameCopy(ModifierMask == KeyModifier::NONE ? aMod : pKey2 + 1);
	if(Key == KEY_ESCAPE)
		Key = KEY_UNKNOWN;
	*pKey = Key;
	*pMask = ModifierMask;
}

static const char *GetModifierNameCopy(int Modifier)
{
	switch(Modifier)
	{
	case KeyModifier::SHIFT: return "shift";
	case KeyModifier::CTRL: return "ctrl";
	case KeyModifier::ALT: return "alt";
	case KeyModifier::GUI: return "gui";
	}
	return "";
}

extern "C" void cpp_binds_key_bind_name(int Key, int ModifierMask, char *pBuf, int BufSize)
{
	pBuf[0] = '\0';
	for(int Modifier = KeyModifier::CTRL; Modifier < KeyModifier::COUNT; Modifier++)
	{
		if(ModifierMask & (1 << Modifier))
		{
			str_append(pBuf, GetModifierNameCopy(Modifier), BufSize);
			str_append(pBuf, "+", BufSize);
		}
	}
	str_append(pBuf, KeyName(Key), BufSize);
}

extern "C" char *cpp_binds_key_bind_command(int ModifierCombination, int Key, const char *pBind)
{
	char aBindName[128];
	cpp_binds_key_bind_name(Key, ModifierCombination, aBindName, sizeof(aBindName));
	int Size = str_length(pBind) * 2 + str_length(aBindName) + 16;
	auto *pBuf = static_cast<char *>(malloc(Size));
	str_format(pBuf, Size, "bind %s \"", aBindName);
	char *pDst = pBuf + str_length(pBuf);
	str_escape(&pDst, pBind, pBuf + Size);
	str_append(pBuf, "\"", Size);
	return pBuf;
}

extern "C" const char *cpp_str_next_token(const char *pStr, const char *pDelim, char *pBuf, int Size)
{
	return str_next_token(pStr, pDelim, pBuf, Size);
}

// ---------------------------------------------------------------- ring buffer, completion
#include <engine/shared/ringbuffer.h>
#include <engine/shared/linereader.h>
#include <algorithm>

static CStaticRingBuffer<char, 64 * 1024, CRingBufferBase::FLAG_RECYCLE> *g_pRing = nullptr;

extern "C" void cpp_ring_reset(int Size)
{
	delete g_pRing;
	g_pRing = new CStaticRingBuffer<char, 64 * 1024, CRingBufferBase::FLAG_RECYCLE>();
}

// allocate an item holding Text; returns 0 on failure
extern "C" int cpp_ring_alloc(const char *pText, int Size)
{
	char *p = g_pRing->Allocate(Size);
	if(!p)
		return 0;
	str_copy(p, pText, Size);
	return 1;
}

extern "C" int cpp_ring_pop() { return g_pRing->PopFirst(); }

// dump items first..last and last..first
extern "C" void cpp_ring_dump()
{
	std::string s = "RING";
	for(char *p = g_pRing->First(); p; p = g_pRing->Next(p))
		s += std::string(" ") + p;
	s += " |";
	for(char *p = g_pRing->Last(); p; p = g_pRing->Prev(p))
		s += std::string(" ") + p;
	Tr(s);
}

extern "C" void cpp_linereader(const char *pData, int Len)
{
	char *pBuf = (char *)malloc(Len + 1);
	memcpy(pBuf, pData, Len);
	pBuf[Len] = 0;
	CLineReader Reader;
	Reader.OpenBuffer(pBuf);
	while(const char *pLine = Reader.Get())
		Tr(std::string("LINE ") + pLine);
	Tr("EOF");
}

extern "C" void cpp_delimiters(const char *pHay, const char *pDelim, int Offset, int *pFound, int *pStart, int *pEnd)
{
	*pFound = str_delimiters_around_offset(pHay, pDelim, Offset, pStart, pEnd);
}

// verbatim copy of SortCompletions (game/client/components/console.cpp)
extern "C" void cpp_sort_completions(const char **ppItems, int Num, const char *pSearch)
{
	std::vector<const char *> vCompletions(ppItems, ppItems + Num);
	if(pSearch[0] != '\0')
	{
		std::sort(vCompletions.begin(), vCompletions.end(), [pSearch](const char *pA, const char *pB) {
			const char *pMatchA = str_find_nocase(pA, pSearch);
			const char *pMatchB = str_find_nocase(pB, pSearch);
			int MatchPosA = pMatchA ? (pMatchA - pA) : -1;
			int MatchPosB = pMatchB ? (pMatchB - pB) : -1;
			if(MatchPosA != MatchPosB)
				return MatchPosA < MatchPosB;
			int LenA = str_length(pA);
			int LenB = str_length(pB);
			if(LenA != LenB)
				return LenA < LenB;
			return str_comp_nocase(pA, pB) < 0;
		});
	}
	for(const char *p : vCompletions)
		Tr(std::string("SORT ") + p);
}
