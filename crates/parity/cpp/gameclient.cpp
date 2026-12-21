// C ABI shims over the original game client code for
// crates/parity/tests/gameclient.rs.
//
// The game client translation units (gameclient.cpp, the components) cannot
// be compiled on their own, so the code under test is copied verbatim from
// vendor/ddnet into the "extracted" section by
// scripts/gen_gameclient_parity_shim.py. The classes it belongs to are
// declared here with only the members that code touches.
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <limits>
#include <string>
#include <vector>

#include <base/bezier.h>
#include <base/math.h>
#include <base/str.h>
#include <base/vmath.h>
#include <engine/shared/config.h>
#include <game/teamscore.h>
#include <generated/protocol.h>

#ifndef MAX_NAME_LENGTH
#define MAX_NAME_LENGTH 16
#endif

class CGameClient;

// `CServerInfo` (GetGameInfo reads the game type only)
struct CServerInfo
{
	char m_aGameType[16];
};

// `CChat` (LineShouldHighlight only)
class CChat
{
public:
	static bool LineShouldHighlight(const char *pLine, const char *pName);
};

// `CControls` with the state ClampMousePos reads
struct CFakeSpecInfo
{
	bool m_Active;
	int m_SpectatorId;
};
struct CFakeSnap
{
	CFakeSpecInfo m_SpecInfo;
};
struct CFakeGameClient
{
	CFakeSnap m_Snap;
};
struct CFakeCollision
{
	int m_W, m_H;
	int GetWidth() const { return m_W; }
	int GetHeight() const { return m_H; }
};
class CControls
{
public:
	CFakeGameClient m_GC;
	CFakeCollision m_Col;
	CFakeGameClient *GameClient() { return &m_GC; }
	CFakeCollision *Collision() { return &m_Col; }
	vec2 m_aMousePos[2];
	void ClampMousePos();
	float GetMinMouseDistance() const;
	float GetMaxMouseDistance() const;
};

// `CCamera::ZOOM_STEP`/`ZoomStepsToValue` (camera.h)
class CCamera
{
public:
	static constexpr float ZOOM_STEP = 0.866025f;
	static float ZoomStepsToValue(float Steps) { return std::pow(CCamera::ZOOM_STEP, Steps); }
};

// `CMultiView` with the state CalculateZoom/CalculateMultiplier use
struct CFakeGraphics
{
	float m_Aspect;
	float ScreenAspect() const { return m_Aspect; }
};
class CMultiView
{
public:
	CFakeGraphics m_G;
	CFakeGraphics *Graphics() { return &m_G; }
	float m_PersonalZoom;
	float m_OldPersonalZoom;
	vec2 m_OldPos;
	bool m_Teleported;
	float m_OldCameraDistance;
	float CalculateMultiplier(vec2 TargetPos);
	float CalculateZoom(vec2 MinPos, vec2 MaxPos, float Vel);
};

// ---- extracted ----

// game/client/gameclient.h:78
class CGameInfo
{
public:
	bool m_FlagStartsRace;
	bool m_TimeScore;
	bool m_UnlimitedAmmo;
	bool m_DDRaceRecordMessage;
	bool m_RaceRecordMessage;
	bool m_RaceSounds;

	bool m_AllowEyeWheel;
	bool m_AllowHookColl;
	bool m_AllowZoom;

	bool m_BugDDRaceGhost;
	bool m_BugDDRaceInput;
	bool m_BugFNGLaserRange;
	bool m_BugVanillaBounce;

	bool m_PredictFNG;
	bool m_PredictDDRace;
	bool m_PredictDDRaceTiles;
	bool m_PredictVanilla;

	bool m_EntitiesDDNet;
	bool m_EntitiesDDRace;
	bool m_EntitiesRace;
	bool m_EntitiesFNG;
	bool m_EntitiesVanilla;
	bool m_EntitiesBW;
	bool m_EntitiesFDDrace;

	bool m_Race;
	bool m_Pvp;

	bool m_DontMaskEntities;
	bool m_AllowXSkins;

	bool m_HudHealthArmor;
	bool m_HudAmmo;
	bool m_HudDDRace;

	bool m_NoWeakHookAndBounce;
	bool m_NoSkinChangeForFrozen;

	bool m_DDRaceTeam;

	bool m_PredictEvents;

	bool m_OldLaser;

	// zero if the server does not send them
	int m_MinTeamSize;
	int m_MaxTeamSize;

	int m_NumDDRaceTeams;
};

// game/client/gameclient.cpp:1492
static CGameInfo GetGameInfo(const CNetObj_GameInfoEx *pInfoEx, int InfoExSize, const CServerInfo *pFallbackServerInfo)
{
	int Version = -1;
	if(InfoExSize >= 12)
	{
		Version = pInfoEx->m_Version;
	}
	else if(InfoExSize >= 8)
	{
		Version = std::min(pInfoEx->m_Version, 4);
	}
	else if(InfoExSize >= 4)
	{
		Version = 0;
	}
	int Flags = 0;
	if(Version >= 0)
	{
		Flags = pInfoEx->m_Flags;
	}
	int Flags2 = 0;
	if(Version >= 5)
	{
		Flags2 = pInfoEx->m_Flags2;
	}
	bool Race;
	bool FastCap;
	bool FNG;
	bool DDRace;
	bool DDNet;
	bool BlockWorlds;
	bool City;
	bool Vanilla;
	bool Plus;
	bool FDDrace;
	if(Version < 1)
	{
		// The game type is intentionally only available inside this
		// `if`. Game type sniffing should be avoided and ideally not
		// extended. Mods should set the relevant game flags instead.
		const char *pGameType = pFallbackServerInfo->m_aGameType;
		Race = str_find_nocase(pGameType, "race") || str_find_nocase(pGameType, "fastcap");
		FastCap = str_find_nocase(pGameType, "fastcap");
		FNG = str_find_nocase(pGameType, "fng");
		DDRace = str_find_nocase(pGameType, "ddrace") || str_find_nocase(pGameType, "mkrace");
		DDNet = str_find_nocase(pGameType, "ddracenet") || str_find_nocase(pGameType, "ddnet");
		BlockWorlds = str_startswith(pGameType, "bw  ") || str_comp_nocase(pGameType, "bw") == 0;
		City = str_find_nocase(pGameType, "city");
		Vanilla = str_comp(pGameType, "DM") == 0 || str_comp(pGameType, "TDM") == 0 || str_comp(pGameType, "CTF") == 0;
		Plus = str_find(pGameType, "+");
		FDDrace = false;
	}
	else
	{
		Race = Flags & GAMEINFOFLAG_GAMETYPE_RACE;
		FastCap = Flags & GAMEINFOFLAG_GAMETYPE_FASTCAP;
		FNG = Flags & GAMEINFOFLAG_GAMETYPE_FNG;
		DDRace = Flags & GAMEINFOFLAG_GAMETYPE_DDRACE;
		DDNet = Flags & GAMEINFOFLAG_GAMETYPE_DDNET;
		BlockWorlds = Flags & GAMEINFOFLAG_GAMETYPE_BLOCK_WORLDS;
		Vanilla = Flags & GAMEINFOFLAG_GAMETYPE_VANILLA;
		Plus = Flags & GAMEINFOFLAG_GAMETYPE_PLUS;
		City = Version >= 5 && Flags2 & GAMEINFOFLAG2_GAMETYPE_CITY;
		FDDrace = Version >= 6 && Flags2 & GAMEINFOFLAG2_GAMETYPE_FDDRACE;

		// Ensure invariants upheld by the server info parsing business.
		DDRace = DDRace || DDNet || FDDrace;
		Race = Race || FastCap || DDRace;
	}

	CGameInfo Info;
	Info.m_FlagStartsRace = FastCap;
	Info.m_TimeScore = Race;
	Info.m_UnlimitedAmmo = Race;
	Info.m_DDRaceRecordMessage = DDRace && !DDNet;
	Info.m_RaceRecordMessage = DDNet || (Race && !DDRace);
	Info.m_RaceSounds = DDRace || FNG || BlockWorlds;
	Info.m_AllowEyeWheel = DDRace || BlockWorlds || City || Plus;
	Info.m_AllowHookColl = DDRace;
	Info.m_AllowZoom = Race || BlockWorlds || City;
	Info.m_BugDDRaceGhost = DDRace;
	Info.m_BugDDRaceInput = DDRace;
	Info.m_BugFNGLaserRange = FNG;
	Info.m_BugVanillaBounce = Vanilla;
	Info.m_PredictFNG = FNG;
	Info.m_PredictDDRace = DDRace;
	Info.m_PredictDDRaceTiles = DDRace && !BlockWorlds;
	Info.m_PredictVanilla = Vanilla || FastCap;
	Info.m_EntitiesDDNet = DDNet;
	Info.m_EntitiesDDRace = DDRace;
	Info.m_EntitiesRace = Race;
	Info.m_EntitiesFNG = FNG;
	Info.m_EntitiesVanilla = Vanilla;
	Info.m_EntitiesBW = BlockWorlds;
	Info.m_Race = Race;
	Info.m_Pvp = !Race;
	Info.m_DontMaskEntities = !DDNet;
	Info.m_AllowXSkins = false;
	Info.m_EntitiesFDDrace = FDDrace;
	Info.m_HudHealthArmor = true;
	Info.m_HudAmmo = true;
	Info.m_HudDDRace = false;
	Info.m_NoWeakHookAndBounce = false;
	Info.m_NoSkinChangeForFrozen = false;
	Info.m_DDRaceTeam = false;
	Info.m_PredictEvents = Vanilla;
	Info.m_MinTeamSize = 0;
	Info.m_MaxTeamSize = 0;
	Info.m_NumDDRaceTeams = 65; // `TEAM_SUPER + 1`, fallback for ddrace64 servers
	Info.m_OldLaser = false;

	if(Version >= 0)
	{
		Info.m_TimeScore = Flags & GAMEINFOFLAG_TIMESCORE;
	}
	if(Version >= 2)
	{
		Info.m_FlagStartsRace = Flags & GAMEINFOFLAG_FLAG_STARTS_RACE;
		Info.m_UnlimitedAmmo = Flags & GAMEINFOFLAG_UNLIMITED_AMMO;
		Info.m_DDRaceRecordMessage = Flags & GAMEINFOFLAG_DDRACE_RECORD_MESSAGE;
		Info.m_RaceRecordMessage = Flags & GAMEINFOFLAG_RACE_RECORD_MESSAGE;
		Info.m_AllowEyeWheel = Flags & GAMEINFOFLAG_ALLOW_EYE_WHEEL;
		Info.m_AllowHookColl = Flags & GAMEINFOFLAG_ALLOW_HOOK_COLL;
		Info.m_AllowZoom = Flags & GAMEINFOFLAG_ALLOW_ZOOM;
		Info.m_BugDDRaceGhost = Flags & GAMEINFOFLAG_BUG_DDRACE_GHOST;
		Info.m_BugDDRaceInput = Flags & GAMEINFOFLAG_BUG_DDRACE_INPUT;
		Info.m_BugFNGLaserRange = Flags & GAMEINFOFLAG_BUG_FNG_LASER_RANGE;
		Info.m_BugVanillaBounce = Flags & GAMEINFOFLAG_BUG_VANILLA_BOUNCE;
		Info.m_PredictFNG = Flags & GAMEINFOFLAG_PREDICT_FNG;
		Info.m_PredictDDRace = Flags & GAMEINFOFLAG_PREDICT_DDRACE;
		Info.m_PredictDDRaceTiles = Flags & GAMEINFOFLAG_PREDICT_DDRACE_TILES;
		Info.m_PredictVanilla = Flags & GAMEINFOFLAG_PREDICT_VANILLA;
		Info.m_EntitiesDDNet = Flags & GAMEINFOFLAG_ENTITIES_DDNET;
		Info.m_EntitiesDDRace = Flags & GAMEINFOFLAG_ENTITIES_DDRACE;
		Info.m_EntitiesRace = Flags & GAMEINFOFLAG_ENTITIES_RACE;
		Info.m_EntitiesFNG = Flags & GAMEINFOFLAG_ENTITIES_FNG;
		Info.m_EntitiesVanilla = Flags & GAMEINFOFLAG_ENTITIES_VANILLA;
	}
	if(Version >= 3)
	{
		Info.m_Race = Flags & GAMEINFOFLAG_RACE;
		Info.m_DontMaskEntities = Flags & GAMEINFOFLAG_DONT_MASK_ENTITIES;
	}
	if(Version >= 4)
	{
		Info.m_EntitiesBW = Flags & GAMEINFOFLAG_ENTITIES_BW;
	}
	if(Version >= 5)
	{
		Info.m_AllowXSkins = Flags2 & GAMEINFOFLAG2_ALLOW_X_SKINS;
	}
	if(Version >= 6)
	{
		Info.m_EntitiesFDDrace = Flags2 & GAMEINFOFLAG2_ENTITIES_FDDRACE;
	}
	if(Version >= 7)
	{
		Info.m_HudHealthArmor = Flags2 & GAMEINFOFLAG2_HUD_HEALTH_ARMOR;
		Info.m_HudAmmo = Flags2 & GAMEINFOFLAG2_HUD_AMMO;
		Info.m_HudDDRace = Flags2 & GAMEINFOFLAG2_HUD_DDRACE;
	}
	if(Version >= 8)
	{
		Info.m_NoWeakHookAndBounce = Flags2 & GAMEINFOFLAG2_NO_WEAK_HOOK;
	}
	if(Version >= 9)
	{
		Info.m_NoSkinChangeForFrozen = Flags2 & GAMEINFOFLAG2_NO_SKIN_CHANGE_FOR_FROZEN;
	}
	if(Version >= 10)
	{
		Info.m_DDRaceTeam = Flags2 & GAMEINFOFLAG2_DDRACE_TEAM;
	}
	if(Version >= 11)
	{
		Info.m_PredictEvents = Flags2 & GAMEINFOFLAG2_PREDICT_EVENTS;
	}
	if(Version >= 12)
	{
		Info.m_MinTeamSize = pInfoEx->m_MinTeamSize;
		Info.m_MaxTeamSize = pInfoEx->m_MaxTeamSize;
		// Servers from before this field was added send 0, and this client cannot represent more
		// teams than it was compiled with. Fall back to our own count for anything out of range.
		const int NumDDRaceTeams = pInfoEx->m_NumDDRaceTeams;
		Info.m_NumDDRaceTeams = NumDDRaceTeams > TEAM_FLOCK + 1 && NumDDRaceTeams <= NUM_DDRACE_TEAMS ? NumDDRaceTeams : NUM_DDRACE_TEAMS;
		Info.m_OldLaser = Flags2 & GAMEINFOFLAG2_OLD_LASER;
	}

	return Info;
}

// game/client/race.h:8
class CRaceHelper
{
	const CGameClient *m_pGameClient;

	int m_aFlagIndex[2] = {-1, -1};

public:
	void Init(const CGameClient *pGameClient);

	// these functions return the time in milliseconds, time -1 is invalid
	static int TimeFromSecondsStr(const char *pStr); // x.xxx
	static int TimeFromStr(const char *pStr); // x minute(s) x.xxx second(s)
	static int TimeFromFinishMessage(const char *pStr, char *pNameBuf, int NameBufSize); // xxx finished in: x minute(s) x.xxx second(s)

	bool IsStart(vec2 Prev, vec2 Pos) const;
};

// game/client/race.cpp:39
int CRaceHelper::TimeFromSecondsStr(const char *pStr)
{
	while(*pStr == ' ') // skip leading spaces
		pStr++;
	if(!str_isnum(*pStr))
		return -1;
	int Time = str_toint(pStr) * 1000;
	while(str_isnum(*pStr))
		pStr++;
	if(*pStr == '.' || *pStr == ',')
	{
		pStr++;
		static const int s_aMult[3] = {100, 10, 1};
		for(size_t i = 0; i < std::size(s_aMult) && str_isnum(pStr[i]); i++)
			Time += (pStr[i] - '0') * s_aMult[i];
	}
	return Time;
}

// game/client/race.cpp:58
int CRaceHelper::TimeFromStr(const char *pStr)
{
	static constexpr const char *MINUTES_STR = " minute(s) ";
	static constexpr const char *SECONDS_STR = " second(s)";

	const char *pSeconds = str_find(pStr, SECONDS_STR);
	if(!pSeconds)
		return -1;

	const char *pMinutes = str_find(pStr, MINUTES_STR);
	if(pMinutes)
	{
		while(*pStr == ' ') // skip leading spaces
			pStr++;
		int SecondsTime = TimeFromSecondsStr(pMinutes + str_length(MINUTES_STR));
		if(SecondsTime == -1 || !str_isnum(*pStr))
			return -1;
		return str_toint(pStr) * 60 * 1000 + SecondsTime;
	}
	else
	{
		return TimeFromSecondsStr(pStr);
	}
}

// game/client/race.cpp:83
int CRaceHelper::TimeFromFinishMessage(const char *pStr, char *pNameBuf, int NameBufSize)
{
	static const char *const s_pFinishedStr = " finished in: ";
	const char *pFinished = str_find(pStr, s_pFinishedStr);
	if(!pFinished)
		return -1;

	int FinishedPos = pFinished - pStr;
	if(FinishedPos == 0 || FinishedPos >= NameBufSize)
		return -1;

	str_copy(pNameBuf, pStr, FinishedPos + 1);

	return TimeFromStr(pFinished + str_length(s_pFinishedStr));
}

// game/client/components/censor.cpp:14
void CensorReplaceWords(char *pBuffer, const std::vector<std::string> &vWords, char Replacement)
{
	if(!pBuffer)
		return;

	for(const auto &Word : vWords)
	{
		const char *pEnd = nullptr;
		const char *pStart = pBuffer;

		while(pStart)
		{
			pStart = str_utf8_find_nocase(pStart, Word.c_str(), &pEnd);
			if(!pStart)
				continue;
			if((pStart == pBuffer || str_utf8_isspace(*(pStart - 1))) && (str_utf8_isspace(*(pEnd))))
			{
				while(pStart != pEnd)
				{
					pBuffer[pStart - pBuffer] = Replacement;
					pStart++;
				}
			}
			pStart = pEnd;
		}
	}
}

// game/client/components/chat.cpp:614
bool CChat::LineShouldHighlight(const char *pLine, const char *pName)
{
	const char *pHit = str_utf8_find_nocase(pLine, pName);

	while(pHit)
	{
		int Length = str_length(pName);

		if(Length > 0 && (pLine == pHit || pHit[-1] == ' ') && (pHit[Length] == 0 || pHit[Length] == ' ' || pHit[Length] == '.' || pHit[Length] == '!' || pHit[Length] == ',' || pHit[Length] == '?' || pHit[Length] == ':'))
			return true;

		pHit = str_utf8_find_nocase(pHit + 1, pName);
	}

	return false;
}

// game/client/components/controls.cpp:487
void CControls::ClampMousePos()
{
	if(GameClient()->m_Snap.m_SpecInfo.m_Active && GameClient()->m_Snap.m_SpecInfo.m_SpectatorId < 0)
	{
		m_aMousePos[g_Config.m_ClDummy].x = std::clamp(m_aMousePos[g_Config.m_ClDummy].x, -201.0f * 32, (Collision()->GetWidth() + 201.0f) * 32.0f);
		m_aMousePos[g_Config.m_ClDummy].y = std::clamp(m_aMousePos[g_Config.m_ClDummy].y, -201.0f * 32, (Collision()->GetHeight() + 201.0f) * 32.0f);
	}
	else
	{
		const float MouseMin = GetMinMouseDistance();
		const float MouseMax = GetMaxMouseDistance();

		float MouseDistance = length(m_aMousePos[g_Config.m_ClDummy]);
		if(MouseDistance < 0.001f)
		{
			m_aMousePos[g_Config.m_ClDummy].x = 0.001f;
			m_aMousePos[g_Config.m_ClDummy].y = 0;
			MouseDistance = 0.001f;
		}
		if(MouseDistance < MouseMin)
			m_aMousePos[g_Config.m_ClDummy] = normalize_pre_length(m_aMousePos[g_Config.m_ClDummy], MouseDistance) * MouseMin;
		MouseDistance = length(m_aMousePos[g_Config.m_ClDummy]);
		if(MouseDistance > MouseMax)
			m_aMousePos[g_Config.m_ClDummy] = normalize_pre_length(m_aMousePos[g_Config.m_ClDummy], MouseDistance) * MouseMax;
	}
}

// game/client/components/controls.cpp:514
float CControls::GetMinMouseDistance() const
{
	return g_Config.m_ClDyncam ? g_Config.m_ClDyncamMinDistance : g_Config.m_ClMouseMinDistance;
}

// game/client/components/controls.cpp:519
float CControls::GetMaxMouseDistance() const
{
	float CameraMaxDistance = 200.0f;
	float FollowFactor = (g_Config.m_ClDyncam ? g_Config.m_ClDyncamFollowFactor : g_Config.m_ClMouseFollowfactor) / 100.0f;
	float DeadZone = g_Config.m_ClDyncam ? g_Config.m_ClDyncamDeadzone : g_Config.m_ClMouseDeadzone;
	float MaxDistance = g_Config.m_ClDyncam ? g_Config.m_ClDyncamMaxDistance : g_Config.m_ClMouseMaxDistance;
	return std::min(FollowFactor != 0.0f ? CameraMaxDistance / FollowFactor + DeadZone : MaxDistance, MaxDistance);
}

// game/client/components/multiview.cpp:17
static float MapValue(float MaxValue, float MinValue, float MaxRange, float MinRange, float Value)
{
	return (MaxRange - MinRange) / (MaxValue - MinValue) * (Value - MinValue) + MinRange;
}

// game/client/components/multiview.cpp:450
float CMultiView::CalculateZoom(vec2 MinPos, vec2 MaxPos, float Vel)
{
	float Ratio = Graphics()->ScreenAspect();
	float ZoomX = 0.0f, ZoomY;

	// only calc two axis if the aspect ratio is not 1:1
	if(Ratio != 1.0f)
		ZoomX = (0.001309f - 0.000328f * Ratio) * (MaxPos.x - MinPos.x) + (0.741413f - 0.032959f * Ratio);

	// calculate the according zoom with linear function
	ZoomY = 0.001309f * (MaxPos.y - MinPos.y) + 0.741413f;
	// choose the highest zoom
	float Zoom = std::max(ZoomX, ZoomY);
	// zoom out to maximum 10 percent of the current zoom for 70 velocity
	float Diff = std::clamp(MapValue(70.0f, 15.0f, Zoom * 0.10f, 0.0f, Vel), 0.0f, Zoom * 0.10f);
	// zoom should stay between 1.1 and 20.0
	Zoom = std::clamp(Zoom + Diff, 1.1f, 20.0f);
	// dont go below default zoom
	Zoom = std::max(CCamera::ZoomStepsToValue(g_Config.m_ClDefaultZoom - 10), Zoom);
	// add the user preference
	Zoom -= Zoom * 0.1f * m_PersonalZoom;
	m_OldPersonalZoom = m_PersonalZoom;

	return Zoom;
}

// game/client/components/multiview.cpp:427
float CMultiView::CalculateMultiplier(vec2 TargetPos)
{
	float MaxCameraDist = 200.0f;
	float MinCameraDist = 20.0f;
	float MaxVel = g_Config.m_ClMultiViewSensitivity / 150.0f;
	float MinVel = 0.007f;
	float CurrentCameraDistance = distance(m_OldPos, TargetPos);
	float UpperLimit = 1.0f;

	if(m_Teleported && CurrentCameraDistance <= 100.0f)
		m_Teleported = false;

	// somebody got teleported very likely
	if((m_Teleported || CurrentCameraDistance - m_OldCameraDistance > 100.0f) && m_OldCameraDistance != 0.0f)
	{
		UpperLimit = 0.1f; // dont try to compensate it by flickering
		m_Teleported = true;
	}
	m_OldCameraDistance = CurrentCameraDistance;

	return std::clamp(MapValue(MaxCameraDist, MinCameraDist, MaxVel, MinVel, CurrentCameraDistance), MinVel, UpperLimit);
}

// ---- hand-written below ----

extern "C" {

// GetGameInfo: the CGameInfo fields in declaration order into out[38]
void cpp_gameclient_get_game_info(const int *pInfoEx, int InfoExSize, const char *pGameType, int *pOut)
{
	CServerInfo Info;
	str_copy(Info.m_aGameType, pGameType);
	CGameInfo G = GetGameInfo((const CNetObj_GameInfoEx *)pInfoEx, InfoExSize, &Info);
	int i = 0;
	for(bool b : {G.m_FlagStartsRace, G.m_TimeScore, G.m_UnlimitedAmmo, G.m_DDRaceRecordMessage, G.m_RaceRecordMessage, G.m_RaceSounds,
		    G.m_AllowEyeWheel, G.m_AllowHookColl, G.m_AllowZoom,
		    G.m_BugDDRaceGhost, G.m_BugDDRaceInput, G.m_BugFNGLaserRange, G.m_BugVanillaBounce,
		    G.m_PredictFNG, G.m_PredictDDRace, G.m_PredictDDRaceTiles, G.m_PredictVanilla,
		    G.m_EntitiesDDNet, G.m_EntitiesDDRace, G.m_EntitiesRace, G.m_EntitiesFNG, G.m_EntitiesVanilla, G.m_EntitiesBW, G.m_EntitiesFDDrace,
		    G.m_Race, G.m_Pvp, G.m_DontMaskEntities, G.m_AllowXSkins,
		    G.m_HudHealthArmor, G.m_HudAmmo, G.m_HudDDRace,
		    G.m_NoWeakHookAndBounce, G.m_NoSkinChangeForFrozen, G.m_DDRaceTeam, G.m_PredictEvents, G.m_OldLaser})
		pOut[i++] = b;
	pOut[i++] = G.m_MinTeamSize;
	pOut[i++] = G.m_MaxTeamSize;
	pOut[i++] = G.m_NumDDRaceTeams;
}

int cpp_gameclient_time_from_seconds_str(const char *pStr) { return CRaceHelper::TimeFromSecondsStr(pStr); }
int cpp_gameclient_time_from_str(const char *pStr) { return CRaceHelper::TimeFromStr(pStr); }
int cpp_gameclient_time_from_finish_message(const char *pStr, char *pName, int NameSize)
{
	return CRaceHelper::TimeFromFinishMessage(pStr, pName, NameSize);
}

// CensorReplaceWords over a NUL-separated word list
void cpp_gameclient_censor(char *pBuffer, const char *pWords, int NumWords, char Replacement)
{
	std::vector<std::string> vWords;
	for(int i = 0; i < NumWords; i++)
	{
		vWords.emplace_back(pWords);
		pWords += str_length(pWords) + 1;
	}
	CensorReplaceWords(pBuffer, vWords, Replacement);
}

int cpp_gameclient_line_should_highlight(const char *pLine, const char *pName)
{
	return CChat::LineShouldHighlight(pLine, pName);
}

// config: dyncam, dyncam_min, dyncam_max, dyncam_follow, dyncam_deadzone,
// mouse_min, mouse_max, mouse_follow, mouse_deadzone, cl_dummy
static void SetMouseConfig(const int *pCfg)
{
	g_Config.m_ClDyncam = pCfg[0];
	g_Config.m_ClDyncamMinDistance = pCfg[1];
	g_Config.m_ClDyncamMaxDistance = pCfg[2];
	g_Config.m_ClDyncamFollowFactor = pCfg[3];
	g_Config.m_ClDyncamDeadzone = pCfg[4];
	g_Config.m_ClMouseMinDistance = pCfg[5];
	g_Config.m_ClMouseMaxDistance = pCfg[6];
	g_Config.m_ClMouseFollowfactor = pCfg[7];
	g_Config.m_ClMouseDeadzone = pCfg[8];
	g_Config.m_ClDummy = pCfg[9];
}

// out: min, max, clamped x, clamped y
void cpp_gameclient_controls_clamp(const int *pCfg, int SpecActive, int SpecId, int W, int H, float x, float y, float *pOut)
{
	SetMouseConfig(pCfg);
	CControls C;
	C.m_GC.m_Snap.m_SpecInfo.m_Active = SpecActive;
	C.m_GC.m_Snap.m_SpecInfo.m_SpectatorId = SpecId;
	C.m_Col.m_W = W;
	C.m_Col.m_H = H;
	C.m_aMousePos[0] = C.m_aMousePos[1] = vec2(-1.0f, -1.0f);
	C.m_aMousePos[g_Config.m_ClDummy] = vec2(x, y);
	C.ClampMousePos();
	pOut[0] = C.GetMinMouseDistance();
	pOut[1] = C.GetMaxMouseDistance();
	pOut[2] = C.m_aMousePos[g_Config.m_ClDummy].x;
	pOut[3] = C.m_aMousePos[g_Config.m_ClDummy].y;
}

// CCubicBezier::With + Evaluate/Derivative at t
void cpp_gameclient_bezier(float a, float b, float c, float d, float t, float *pOut)
{
	CCubicBezier Bez = CCubicBezier::With(a, b, c, d);
	pOut[0] = Bez.Evaluate(t);
	pOut[1] = Bez.Derivative(t);
}

float cpp_gameclient_zoom_steps(float Steps) { return CCamera::ZoomStepsToValue(Steps); }

// state in/out: personal_zoom, old_personal_zoom, old_pos.x, old_pos.y,
// teleported, old_camera_distance; out: zoom, multiplier
void cpp_gameclient_multiview(float *pState, float Aspect, int DefaultZoom, int Sensitivity, float MinX, float MinY, float MaxX, float MaxY, float Vel, float Tx, float Ty, float *pOut)
{
	g_Config.m_ClDefaultZoom = DefaultZoom;
	g_Config.m_ClMultiViewSensitivity = Sensitivity;
	CMultiView M;
	M.m_G.m_Aspect = Aspect;
	M.m_PersonalZoom = pState[0];
	M.m_OldPersonalZoom = pState[1];
	M.m_OldPos = vec2(pState[2], pState[3]);
	M.m_Teleported = pState[4] != 0.0f;
	M.m_OldCameraDistance = pState[5];
	pOut[0] = M.CalculateZoom(vec2(MinX, MinY), vec2(MaxX, MaxY), Vel);
	pOut[1] = M.CalculateMultiplier(vec2(Tx, Ty));
	pState[0] = M.m_PersonalZoom;
	pState[1] = M.m_OldPersonalZoom;
	pState[2] = M.m_OldPos.x;
	pState[3] = M.m_OldPos.y;
	pState[4] = M.m_Teleported;
	pState[5] = M.m_OldCameraDistance;
}

// std::sort of (key, index) pairs by key only: the resulting index order
void cpp_gameclient_std_sort(const int *pKeys, int Num, int *pOutIdx)
{
	std::vector<std::pair<int, int>> v;
	for(int i = 0; i < Num; i++)
		v.emplace_back(pKeys[i], i);
	std::sort(v.begin(), v.end(), [](const std::pair<int, int> &a, const std::pair<int, int> &b) { return a.first < b.first; });
	for(int i = 0; i < Num; i++)
		pOutIdx[i] = v[i].second;
}
}
