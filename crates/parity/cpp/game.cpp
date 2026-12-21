// C ABI shims over the original gamecore / prediction world so
// crates/parity/tests/game.rs can compare the Rust port against it.
//
// The state dumps read private members, so the game headers are included
// with `private`/`protected` turned into `public` (standard headers first, so
// they are unaffected).
#include <algorithm>
#include <bitset>
#include <cmath>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <limits>
#include <list>
#include <map>
#include <memory>
#include <set>
#include <string>
#include <vector>

#include <base/dbg.h>
#include <base/fs.h>
#include <base/hash.h>
#include <base/io.h>
#include <base/log.h>
#include <base/mem.h>
#include <base/str.h>
#include <base/vmath.h>

#include <engine/shared/config.h>
#include <engine/shared/map.h>
#include <engine/storage.h>

#include <generated/protocol.h>

#define private public
#define protected public
#include <game/client/prediction/entities/character.h>
#include <game/client/prediction/entities/door.h>
#include <game/client/prediction/entities/dragger.h>
#include <game/client/prediction/entities/laser.h>
#include <game/client/prediction/entities/pickup.h>
#include <game/client/prediction/entities/plasma.h>
#include <game/client/prediction/entities/projectile.h>
#include <game/client/prediction/gameworld.h>
#include <game/collision.h>
#include <game/gamecore.h>
#include <game/layers.h>
#include <game/mapitems.h>
#include <game/prng.h>
#include <game/teamscore.h>
#undef private
#undef protected

// Weak fallbacks shared with other modules' shims.
__attribute__((weak)) CConfig g_Config;
__attribute__((weak)) void log_log(LEVEL, const char *, const char *, ...) {}
__attribute__((weak)) void log_log_v(LEVEL, const char *, const char *, va_list) {}
__attribute__((weak)) void dbg_msg(const char *, const char *, ...) {}

namespace {

class CGameShimStorage : public IStorage
{
public:
	int NumPaths() const override { return 0; }
	void ListDirectory(int, const char *, FS_LISTDIR_CALLBACK, void *) override {}
	void ListDirectoryInfo(int, const char *, FS_LISTDIR_CALLBACK_FILEINFO, void *) override {}
	IOHANDLE OpenFile(const char *pFilename, int Flags, int, char *pBuffer = nullptr, int BufferSize = 0) override
	{
		if(pBuffer && BufferSize > 0)
			str_copy(pBuffer, pFilename, BufferSize);
		return io_open(pFilename, Flags);
	}
	bool FileExists(const char *, int) override { return false; }
	bool FolderExists(const char *, int) override { return false; }
	bool ReadFile(const char *, int, void **, unsigned *) override { return false; }
	char *ReadFileStr(const char *, int) override { return nullptr; }
	bool RetrieveTimes(const char *, int, time_t *, time_t *) override { return false; }
	bool CalculateHashes(const char *, int, SHA256_DIGEST *, unsigned *) override { return false; }
	bool FindFile(const char *, const char *, int, char *, int) override { return false; }
	size_t FindFiles(const char *, const char *, int, std::set<std::string> *) override { return 0; }
	bool RemoveFile(const char *, int) override { return false; }
	bool RemoveFolder(const char *, int) override { return false; }
	bool RenameFile(const char *, const char *, int) override { return false; }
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

CGameShimStorage s_GameStorage;

struct SGameMap
{
	CMap m_Map;
	CLayers m_Layers;
	CCollision m_Collision;
};

typedef std::vector<int> Out;

// Layout mirrors of classes whose members are private by default (`class`
// without an access specifier), to read them in the dumps.
struct SDraggerMirror : CEntity
{
	vec2 m_Core;
	float m_Strength;
	bool m_IgnoreWalls;
	int m_TargetId;
};
struct SDoorMirror : CEntity
{
	vec2 m_To;
	vec2 m_Direction;
	int m_Length;
	bool m_Active;
};
struct SPlasmaMirror : CEntity
{
	vec2 m_Core;
	bool m_Freeze;
	bool m_Explosive;
	int m_ForClientId;
	int m_EvalTick;
	int m_LifeTime;
};
struct STeamsMirror
{
	int m_aTeam[MAX_CLIENTS];
	bool m_aIsSolo[MAX_CLIENTS];
	int m_NumDDRaceTeams;
};
static_assert(sizeof(SDraggerMirror) == sizeof(CDragger));
static_assert(sizeof(SDoorMirror) == sizeof(CDoor));
static_assert(sizeof(SPlasmaMirror) == sizeof(CPlasma));
static_assert(sizeof(STeamsMirror) == sizeof(CTeamsCore));

int FB(float f)
{
	int i;
	mem_copy(&i, &f, sizeof(i));
	return i;
}
float BF(int i)
{
	float f;
	mem_copy(&f, &i, sizeof(f));
	return f;
}

void PushV(Out &o, vec2 v)
{
	o.push_back(FB(v.x));
	o.push_back(FB(v.y));
}

void PushInput(Out &o, const CNetObj_PlayerInput &In)
{
	const int *p = (const int *)&In;
	for(int i = 0; i < 10; i++)
		o.push_back(p[i]);
}

void DumpCore(Out &o, const CCharacterCore &C)
{
	PushV(o, C.m_Pos);
	PushV(o, C.m_Vel);
	PushV(o, C.m_HookPos);
	PushV(o, C.m_HookDir);
	PushV(o, C.m_HookTeleBase);
	o.push_back(C.m_HookTick);
	o.push_back(C.m_HookState);
	o.push_back(C.m_HookedPlayer);
	o.push_back((int)C.m_AttachedPlayers.size());
	for(int Id : C.m_AttachedPlayers)
		o.push_back(Id);
	o.push_back(C.m_ActiveWeapon);
	for(const auto &W : C.m_aWeapons)
	{
		o.push_back(W.m_AmmoRegenStart);
		o.push_back(W.m_Ammo);
		o.push_back(W.m_Ammocost);
		o.push_back(W.m_Got);
	}
	PushV(o, C.m_Ninja.m_ActivationDir);
	o.push_back(C.m_Ninja.m_ActivationTick);
	o.push_back(C.m_Ninja.m_CurrentMoveTime);
	o.push_back(C.m_Ninja.m_OldVelAmount);
	o.push_back(C.m_NewHook);
	o.push_back(C.m_Jumped);
	o.push_back(C.m_JumpedTotal);
	o.push_back(C.m_Jumps);
	o.push_back(C.m_Direction);
	o.push_back(C.m_Angle);
	PushInput(o, C.m_Input);
	o.push_back(C.m_TriggeredEvents);
	o.push_back(C.m_Id);
	o.push_back(C.m_Reset);
	o.push_back(C.m_Colliding);
	o.push_back(C.m_LeftWall);
	const bool aFlags[] = {C.m_Solo, C.m_Jetpack, C.m_CollisionDisabled, C.m_EndlessHook, C.m_EndlessJump, C.m_HammerHitDisabled,
		C.m_GrenadeHitDisabled, C.m_LaserHitDisabled, C.m_ShotgunHitDisabled, C.m_HookHitDisabled, C.m_Super, C.m_Invincible,
		C.m_HasTelegunGun, C.m_HasTelegunGrenade, C.m_HasTelegunLaser};
	for(bool b : aFlags)
		o.push_back(b);
	o.push_back(C.m_FreezeStart);
	o.push_back(C.m_FreezeEnd);
	o.push_back(C.m_IsInFreeze);
	o.push_back(C.m_DeepFrozen);
	o.push_back(C.m_LiveFrozen);
	for(int i = 0; i < CTuningParams::Num(); i++)
		o.push_back(C.m_Tuning.NetworkArray()[i]);
	o.push_back(C.m_MoveRestrictions);
}

// Inverse of DumpCore (the attached players are given as count + ids).
const int *LoadCore(CCharacterCore &C, const int *p)
{
	auto V = [&]() { vec2 v(BF(p[0]), BF(p[1])); p += 2; return v; };
	C.m_Pos = V();
	C.m_Vel = V();
	C.m_HookPos = V();
	C.m_HookDir = V();
	C.m_HookTeleBase = V();
	C.m_HookTick = *p++;
	C.m_HookState = *p++;
	C.m_HookedPlayer = *p++;
	int n = *p++;
	C.m_AttachedPlayers.clear();
	for(int i = 0; i < n; i++)
		C.m_AttachedPlayers.insert(*p++);
	C.m_ActiveWeapon = *p++;
	for(auto &W : C.m_aWeapons)
	{
		W.m_AmmoRegenStart = *p++;
		W.m_Ammo = *p++;
		W.m_Ammocost = *p++;
		W.m_Got = *p++;
	}
	C.m_Ninja.m_ActivationDir = V();
	C.m_Ninja.m_ActivationTick = *p++;
	C.m_Ninja.m_CurrentMoveTime = *p++;
	C.m_Ninja.m_OldVelAmount = *p++;
	C.m_NewHook = *p++;
	C.m_Jumped = *p++;
	C.m_JumpedTotal = *p++;
	C.m_Jumps = *p++;
	C.m_Direction = *p++;
	C.m_Angle = *p++;
	mem_copy(&C.m_Input, p, sizeof(C.m_Input));
	p += 10;
	C.m_TriggeredEvents = *p++;
	C.m_Id = *p++;
	C.m_Reset = *p++;
	C.m_Colliding = *p++;
	C.m_LeftWall = *p++;
	bool *apFlags[] = {&C.m_Solo, &C.m_Jetpack, &C.m_CollisionDisabled, &C.m_EndlessHook, &C.m_EndlessJump, &C.m_HammerHitDisabled,
		&C.m_GrenadeHitDisabled, &C.m_LaserHitDisabled, &C.m_ShotgunHitDisabled, &C.m_HookHitDisabled, &C.m_Super, &C.m_Invincible,
		&C.m_HasTelegunGun, &C.m_HasTelegunGrenade, &C.m_HasTelegunLaser};
	for(bool *b : apFlags)
		*b = *p++;
	C.m_FreezeStart = *p++;
	C.m_FreezeEnd = *p++;
	C.m_IsInFreeze = *p++;
	C.m_DeepFrozen = *p++;
	C.m_LiveFrozen = *p++;
	for(int i = 0; i < CTuningParams::Num(); i++)
		C.m_Tuning.NetworkArray()[i] = *p++;
	C.m_MoveRestrictions = *p++;
	return p;
}

void DumpBase(Out &o, const CEntity *e)
{
	o.push_back(e->m_ObjType);
	o.push_back(e->m_Id);
	o.push_back(e->m_MarkedForDestroy);
	PushV(o, e->m_Pos);
	o.push_back(FB(e->m_ProximityRadius));
	o.push_back(e->m_Number);
	o.push_back(e->m_Layer);
	o.push_back(e->m_SnapTicks);
	o.push_back(e->m_DestroyTick);
	o.push_back(e->m_LastRenderTick);
}

void DumpCharacter(Out &o, CCharacter *c)
{
	o.push_back(c->m_IsLocal);
	o.push_back(c->m_NinjaJetpack);
	o.push_back(c->m_FreezeTime);
	o.push_back(c->m_FrozenLastTick);
	PushV(o, c->m_PrevPos);
	PushV(o, c->m_PrevPrevPos);
	o.push_back(c->m_TeleCheckpoint);
	o.push_back(c->m_TileIndex);
	o.push_back(c->m_TileFIndex);
	o.push_back(c->m_LastRefillJumps);
	o.push_back(c->m_LastSnapWeapon);
	o.push_back(c->m_KeepHooked);
	o.push_back(c->m_GameTeam);
	o.push_back(c->m_CanMoveInFreeze);
	for(int w = 0; w < 4; w++)
	{
		unsigned v = 0;
		for(int b = 0; b < 32; b++)
			if(c->m_NinjaHitClients.test(w * 32 + b))
				v |= 1u << b;
		o.push_back((int)v);
	}
	o.push_back(c->m_LastWeapon);
	o.push_back(c->m_QueuedWeapon);
	o.push_back(c->m_ReloadTimer);
	o.push_back(c->m_AttackTick);
	o.push_back(c->m_MoveRestrictions);
	o.push_back(c->m_PainSoundTimer);
	PushInput(o, c->m_LatestPrevInput);
	PushInput(o, c->m_LatestInput);
	PushInput(o, c->m_PrevInput);
	PushInput(o, c->m_Input);
	PushInput(o, c->m_SavedInput);
	o.push_back(c->m_NumInputs);
	o.push_back(c->m_TuneZone);
	o.push_back(c->m_TuneZoneOverride);
	DumpCore(o, c->m_Core);
	o.push_back(c->m_StrongWeakId);
	o.push_back(c->m_LastWeaponSwitchTick);
	o.push_back(c->m_LastTuneZoneTick);
	o.push_back(c->m_Interfering);
}

void DumpEntity(Out &o, int Type, CEntity *e)
{
	DumpBase(o, e);
	switch(Type)
	{
	case CGameWorld::ENTTYPE_CHARACTER: DumpCharacter(o, (CCharacter *)e); break;
	case CGameWorld::ENTTYPE_PROJECTILE:
	{
		auto *p = (CProjectile *)e;
		PushV(o, p->m_Direction);
		o.push_back(p->m_LifeSpan);
		o.push_back(p->m_Owner);
		o.push_back(p->m_Type);
		o.push_back(p->m_SoundImpact);
		o.push_back(p->m_StartTick);
		o.push_back(p->m_Explosive);
		o.push_back(p->m_Bouncing);
		o.push_back(p->m_Freeze);
		o.push_back(p->m_TuneZone);
		break;
	}
	case CGameWorld::ENTTYPE_LASER:
	{
		auto *l = (CLaser *)e;
		PushV(o, l->m_From);
		PushV(o, l->m_Dir);
		o.push_back(FB(l->m_Energy));
		o.push_back(l->m_Bounces);
		o.push_back(l->m_EvalTick);
		o.push_back(l->m_Owner);
		o.push_back(l->m_ZeroEnergyBounceInLastTick);
		PushV(o, l->m_PrevPos);
		o.push_back(l->m_Type);
		o.push_back(l->m_TuneZone);
		break;
	}
	case CGameWorld::ENTTYPE_PICKUP:
	{
		auto *p = (CPickup *)e;
		o.push_back(p->m_Type);
		o.push_back(p->m_Subtype);
		o.push_back(p->m_Flags);
		PushV(o, p->m_Core);
		o.push_back(p->m_IsCoreActive);
		break;
	}
	case CGameWorld::ENTTYPE_DRAGGER:
	{
		auto *d = (SDraggerMirror *)e;
		PushV(o, d->m_Core);
		o.push_back(FB(d->m_Strength));
		o.push_back(d->m_IgnoreWalls);
		o.push_back(d->m_TargetId);
		break;
	}
	case CGameWorld::ENTTYPE_DOOR:
	{
		auto *d = (SDoorMirror *)e;
		PushV(o, d->m_To);
		o.push_back(d->m_Active);
		if(d->m_Active)
		{
			PushV(o, d->m_Direction);
			o.push_back(d->m_Length);
		}
		break;
	}
	case CGameWorld::ENTTYPE_PLASMA:
	{
		auto *p = (SPlasmaMirror *)e;
		PushV(o, p->m_Core);
		o.push_back(p->m_Freeze);
		o.push_back(p->m_Explosive);
		o.push_back(p->m_ForClientId);
		o.push_back(p->m_EvalTick);
		o.push_back(p->m_LifeTime);
		break;
	}
	}
}

void DumpTeams(Out &o, const CTeamsCore &Teams)
{
	const STeamsMirror &T = (const STeamsMirror &)Teams;
	for(int i = 0; i < MAX_CLIENTS; i++)
		o.push_back(T.m_aTeam[i]);
	for(int i = 0; i < MAX_CLIENTS; i++)
		o.push_back(T.m_aIsSolo[i]);
	o.push_back(T.m_NumDDRaceTeams);
}

void DumpSwitchers(Out &o, const std::vector<SSwitchers> &v)
{
	o.push_back((int)v.size());
	for(const auto &s : v)
	{
		o.push_back(s.m_Initial);
		for(int j = 0; j < NUM_DDRACE_TEAMS; j++)
		{
			o.push_back(s.m_aStatus[j]);
			o.push_back(s.m_aEndTick[j]);
			o.push_back(s.m_aType[j]);
			o.push_back(s.m_aLastUpdateTick[j]);
		}
	}
}

int CopyOut(const Out &o, int *pOut, int Max)
{
	int n = (int)o.size();
	for(int i = 0; i < n && i < Max; i++)
		pOut[i] = o[i];
	return n;
}

// ---------------------------------------------------------------------------
// core worlds

struct SCoreWorld
{
	SGameMap *m_pMap;
	CWorldCore m_World;
	CTeamsCore m_Teams;
	CPrng m_Prng;
	CCharacterCore m_aCores[MAX_CLIENTS];
	CCharacterCore m_aExternal[MAX_CLIENTS];
};

// ---------------------------------------------------------------------------
// prediction worlds

struct SGameWorld
{
	SGameMap *m_pMap;
	CTuningParams m_aTuning[TuneZone::NUM];
	CGameWorld m_World;
};

} // namespace

extern "C" {

void cpp_game_set_config(const int *p)
{
	g_Config.m_SvHit = p[0];
	g_Config.m_SvDeepfly = p[1];
	g_Config.m_SvFreezeDelay = p[2];
	g_Config.m_SvDraggerRange = p[3];
	g_Config.m_SvTeam = p[4];
	g_Config.m_ClAntiPingPlayers = p[5];
	g_Config.m_ClPredictEvents = p[6];
	g_Config.m_SndEnable = p[7];
	g_Config.m_SvOldTeleportHook = p[8];
	g_Config.m_SvOldTeleportWeapons = p[9];
}

void *cpp_game_map_load(const char *pPath)
{
	SGameMap *pMap = new SGameMap;
	if(!pMap->m_Map.Load(&s_GameStorage, pPath, IStorage::TYPE_ABSOLUTE))
	{
		delete pMap;
		return nullptr;
	}
	pMap->m_Layers.Init(&pMap->m_Map, false, false);
	pMap->m_Collision.Init(&pMap->m_Layers);
	return pMap;
}
void cpp_game_map_free(void *p) { delete static_cast<SGameMap *>(p); }
int cpp_game_map_highest_switch(void *p) { return static_cast<SGameMap *>(p)->m_Collision.m_HighestSwitchNumber; }
// FNV-1a over the door layer as GetDoorTile reports it; 0 without one.
unsigned cpp_game_map_door_hash(void *p)
{
	const CCollision &C = static_cast<SGameMap *>(p)->m_Collision;
	if(!C.m_pDoor)
		return 0;
	unsigned h = 2166136261u;
	for(int i = 0; i < C.GetWidth() * C.GetHeight(); i++)
	{
		// as GetDoorTile reports it (tiles without an index read as zero)
		CDoorTile Tile;
		C.GetDoorTile(i, &Tile);
		const unsigned char a[3] = {Tile.m_Index, Tile.m_Flags, Tile.m_Number};
		for(unsigned char b : a)
			h = (h ^ b) * 16777619u;
	}
	return h;
}

// tuning helpers
int cpp_game_tuning_default(int *pOut)
{
	CTuningParams t;
	for(int i = 0; i < CTuningParams::Num(); i++)
		pOut[i] = t.NetworkArray()[i];
	return CTuningParams::Num();
}
int cpp_game_tuning_set(int *pInts, int Index, float Value)
{
	CTuningParams t;
	mem_copy(t.NetworkArray(), pInts, sizeof(int) * CTuningParams::Num());
	bool r = t.Set(Index, Value);
	mem_copy(pInts, t.NetworkArray(), sizeof(int) * CTuningParams::Num());
	return r;
}
int cpp_game_tuning_set_name(int *pInts, const char *pName, float Value)
{
	CTuningParams t;
	mem_copy(t.NetworkArray(), pInts, sizeof(int) * CTuningParams::Num());
	bool r = t.Set(pName, Value);
	mem_copy(pInts, t.NetworkArray(), sizeof(int) * CTuningParams::Num());
	return r;
}
int cpp_game_tuning_get_name(const int *pInts, const char *pName, float *pValue)
{
	CTuningParams t;
	mem_copy(t.NetworkArray(), pInts, sizeof(int) * CTuningParams::Num());
	return t.Get(pName, pValue);
}
float cpp_game_tuning_fire_delay(const int *pInts, int Weapon)
{
	CTuningParams t;
	mem_copy(t.NetworkArray(), pInts, sizeof(int) * CTuningParams::Num());
	return t.GetWeaponFireDelay(Weapon);
}

// misc free functions
float cpp_game_velocity_ramp(float v, float s, float r, float c) { return VelocityRamp(v, s, r, c); }
void cpp_game_count_input(int Prev, int Cur, int *pOut)
{
	CInputCount c = CountInput(Prev, Cur);
	pOut[0] = c.m_Presses;
	pOut[1] = c.m_Releases;
}
void cpp_game_calc_pos(float px, float py, float vx, float vy, float c, float s, float t, float *pOut)
{
	vec2 r = CalcPos(vec2(px, py), vec2(vx, vy), c, s, t);
	pOut[0] = r.x;
	pOut[1] = r.y;
}
unsigned cpp_game_prng(unsigned long long s0, unsigned long long s1, int n, unsigned *pOut, char *pDesc)
{
	CPrng p;
	uint64_t a[2] = {s0, s1};
	p.Seed(a);
	for(int i = 0; i < n; i++)
		pOut[i] = p.RandomBits();
	str_copy(pDesc, p.Description(), 64);
	return 0;
}
void cpp_game_teams(int SvTeam, const int *pOps, int NumOps, int *pOut)
{
	// ops: (kind, a, b): 0 set team, 1 set solo, 2..4 query SameTeam/CanKeepHook/CanCollide, 5 GetSolo
	g_Config.m_SvTeam = SvTeam;
	CTeamsCore t;
	for(int i = 0; i < NumOps; i++)
	{
		int k = pOps[i * 3], a = pOps[i * 3 + 1], b = pOps[i * 3 + 2];
		int r = 0;
		switch(k)
		{
		case 0: t.Team(a, b); break;
		case 1: t.SetSolo(a, b); break;
		case 2: r = t.SameTeam(a, b); break;
		case 3: r = t.CanKeepHook(a, b); break;
		case 4: r = t.CanCollide(a, b); break;
		case 5: r = t.GetSolo(a); break;
		case 6: r = t.Team(a); break;
		}
		pOut[i] = r;
	}
}

void *cpp_game_cw_new(void *pMap)
{
	SCoreWorld *w = new SCoreWorld;
	w->m_pMap = static_cast<SGameMap *>(pMap);
	return w;
}
void cpp_game_cw_free(void *p) { delete static_cast<SCoreWorld *>(p); }
void cpp_game_cw_seed(void *p, unsigned long long s0, unsigned long long s1)
{
	SCoreWorld *w = static_cast<SCoreWorld *>(p);
	uint64_t a[2] = {s0, s1};
	w->m_Prng.Seed(a);
	w->m_World.m_pPrng = &w->m_Prng;
}
void cpp_game_cw_init_switchers(void *p, int n) { static_cast<SCoreWorld *>(p)->m_World.InitSwitchers(n); }
void cpp_game_cw_set_switch(void *p, int Number, int Team, int Status) { static_cast<SCoreWorld *>(p)->m_World.m_vSwitchers[Number].m_aStatus[Team] = Status; }
void cpp_game_cw_set_team(void *p, int Cid, int Team) { static_cast<SCoreWorld *>(p)->m_Teams.Team(Cid, Team); }
void cpp_game_cw_set_solo(void *p, int Cid, int Solo) { static_cast<SCoreWorld *>(p)->m_Teams.SetSolo(Cid, Solo); }
// External: the core points at the world but is not one of its characters.
static CCharacterCore &Core(SCoreWorld *w, int i, int External) { return External ? w->m_aExternal[i] : w->m_aCores[i]; }
void cpp_game_cw_add(void *p, int i, int External, const int *pState)
{
	SCoreWorld *w = static_cast<SCoreWorld *>(p);
	// External 2: outside the world and with a null world pointer
	CCharacterCore &C = Core(w, i, External != 0);
	C = CCharacterCore();
	C.Init(External == 2 ? nullptr : &w->m_World, &w->m_pMap->m_Collision, &w->m_Teams);
	LoadCore(C, pState);
	if(!External)
		w->m_World.m_apCharacters[i] = &C;
}
void cpp_game_cw_remove(void *p, int i) { static_cast<SCoreWorld *>(p)->m_World.m_apCharacters[i] = nullptr; }
void cpp_game_cw_set_input(void *p, int i, int External, const int *pInput)
{
	mem_copy(&Core(static_cast<SCoreWorld *>(p), i, External).m_Input, pInput, sizeof(CNetObj_PlayerInput));
}
void cpp_game_cw_set_tuning(void *p, int i, int External, const int *pTune)
{
	mem_copy(Core(static_cast<SCoreWorld *>(p), i, External).m_Tuning.NetworkArray(), pTune, sizeof(int) * CTuningParams::Num());
}
void cpp_game_cw_op(void *p, int i, int External, int Op, int a, int b)
{
	CCharacterCore &C = Core(static_cast<SCoreWorld *>(p), i, External);
	switch(Op)
	{
	case 0: C.Tick(a, b); break;
	case 1: C.TickDeferred(); break;
	case 2: C.Move(); break;
	case 3: C.Quantize(); break;
	case 4: C.SetHookedPlayer(a); break;
	}
}
void cpp_game_cw_write(void *p, int i, int External, int *pOut)
{
	CNetObj_CharacterCore Obj;
	mem_zero(&Obj, sizeof(Obj));
	Core(static_cast<SCoreWorld *>(p), i, External).Write(&Obj);
	mem_copy(pOut, &Obj, sizeof(Obj));
}
void cpp_game_cw_read(void *p, int i, int External, const int *pObj)
{
	Core(static_cast<SCoreWorld *>(p), i, External).Read((const CNetObj_CharacterCore *)pObj);
}
void cpp_game_cw_read_ddnet(void *p, int i, int External, const int *pObj)
{
	Core(static_cast<SCoreWorld *>(p), i, External).ReadDDNet((const CNetObj_DDNetCharacter *)pObj);
}
int cpp_game_cw_dump(void *p, int i, int External, int *pOut, int Max)
{
	Out o;
	DumpCore(o, Core(static_cast<SCoreWorld *>(p), i, External));
	return CopyOut(o, pOut, Max);
}
int cpp_game_cw_dump_switchers(void *p, int *pOut, int Max)
{
	Out o;
	DumpSwitchers(o, static_cast<SCoreWorld *>(p)->m_World.m_vSwitchers);
	return CopyOut(o, pOut, Max);
}

// ---------------------------------------------------------------------------

void *cpp_game_gw_new(void *pMap)
{
	SGameWorld *w = new SGameWorld;
	w->m_pMap = static_cast<SGameMap *>(pMap);
	w->m_World.Init(&w->m_pMap->m_Collision, w->m_aTuning, nullptr);
	return w;
}
void cpp_game_gw_free(void *p) { delete static_cast<SGameWorld *>(p); }
static CGameWorld &GW(void *p) { return static_cast<SGameWorld *>(p)->m_World; }
void cpp_game_gw_set_tuning(void *p, int Zone, const int *pTune)
{
	mem_copy(static_cast<SGameWorld *>(p)->m_aTuning[Zone].NetworkArray(), pTune, sizeof(int) * CTuningParams::Num());
}
void cpp_game_gw_set_world_config(void *p, const int *c)
{
	auto &W = GW(p).m_WorldConfig;
	W.m_IsDDRace = c[0];
	W.m_IsVanilla = c[1];
	W.m_IsFNG = c[2];
	W.m_InfiniteAmmo = c[3];
	W.m_PredictTiles = c[4];
	W.m_PredictFreeze = c[5];
	W.m_PredictWeapons = c[6];
	W.m_PredictDDRace = c[7];
	W.m_IsSolo = c[8];
	W.m_UseTuneZones = c[9];
	W.m_BugDDRaceInput = c[10];
	W.m_NoWeakHookAndBounce = c[11];
	W.m_PredictEvents = c[12];
	W.m_OldLaser = c[13];
}
void cpp_game_gw_init_switchers(void *p, int n) { GW(p).m_Core.InitSwitchers(n); }
void cpp_game_gw_set_tick(void *p, int Tick) { GW(p).m_GameTick = Tick; }
void cpp_game_gw_tick(void *p) { GW(p).Tick(); }
void cpp_game_gw_net_begin(void *p, const int *pTeams, int LocalId)
{
	CTeamsCore Teams;
	for(int i = 0; i < MAX_CLIENTS; i++)
	{
		Teams.Team(i, pTeams[i]);
		Teams.SetSolo(i, pTeams[MAX_CLIENTS + i]);
	}
	GW(p).NetObjBegin(Teams, LocalId);
}
void cpp_game_gw_net_char_add(void *p, int Id, const int *pChar, const int *pExt, int GameTeam, int IsLocal)
{
	CNetObj_Character Char;
	mem_copy(&Char, pChar, sizeof(Char));
	CNetObj_DDNetCharacter Ext;
	if(pExt)
		mem_copy(&Ext, pExt, sizeof(Ext));
	GW(p).NetCharAdd(Id, &Char, pExt ? &Ext : nullptr, GameTeam, IsLocal);
}
void cpp_game_gw_net_obj_add(void *p, int Id, int Type, const int *pData, const int *pEx)
{
	GW(p).NetObjAdd(Id, Type, pData, (const CNetObj_EntityEx *)pEx);
}
void cpp_game_gw_net_end(void *p) { GW(p).NetObjEnd(); }
void cpp_game_gw_copy(void *pDst, void *pSrc) { GW(pDst).CopyWorld(&GW(pSrc)); }
void cpp_game_gw_clear(void *p) { GW(p).Clear(); }
int cpp_game_gw_input(void *p, int Cid, int Direct, const int *pInput)
{
	CCharacter *pChar = GW(p).GetCharacterById(Cid);
	if(!pChar)
		return 0;
	if(Direct)
		pChar->OnDirectInput((const CNetObj_PlayerInput *)pInput);
	else
		pChar->OnPredictedInput((const CNetObj_PlayerInput *)pInput);
	return 1;
}
// Client-side manipulations the client performs on characters.
int cpp_game_gw_char_op(void *p, int Cid, int Op, int a)
{
	CGameWorld &W = GW(p);
	CCharacter *pChar = W.GetCharacterById(Cid);
	if(!pChar)
		return 0;
	switch(Op)
	{
	case 0: pChar->Destroy(); break;
	case 1:
		W.RemoveEntity(pChar);
		W.InsertEntity(pChar);
		break;
	case 2: pChar->m_CanMoveInFreeze = a; break;
	case 3: W.ReleaseHooked(Cid); break;
	case 4: pChar->ResetHook(); break;
	case 5: pChar->GiveWeapon(a, false); break;
	case 6: pChar->GiveAllWeapons(); break;
	}
	return 1;
}
int cpp_game_gw_dump(void *p, int *pOut, int Max)
{
	CGameWorld &W = GW(p);
	Out o;
	o.push_back(W.m_GameTick);
	// copies never set m_LocalClientId (CopyWorld leaves it; only NetObjAdd reads it)
	o.push_back(W.m_pParent ? -1 : W.m_LocalClientId);
	// m_IsValidCopy is never initialised for a world without a parent, where it is not read
	o.push_back(W.m_IsValidCopy && W.m_pParent);
	DumpTeams(o, W.m_Teams);
	DumpSwitchers(o, W.m_Core.m_vSwitchers);
	o.push_back((int)W.m_PredictedEvents.size());
	for(const auto &e : W.m_PredictedEvents)
	{
		o.push_back(e.m_EventId);
		PushV(o, e.m_Pos);
		o.push_back(e.m_Id);
		o.push_back(e.m_Tick);
		o.push_back(e.m_ExtraInfo);
		o.push_back(e.m_Handled);
	}
	for(int t = 0; t < CGameWorld::NUM_ENTTYPES; t++)
	{
		int n = 0;
		for(CEntity *e = W.m_apFirstEntityTypes[t]; e; e = e->m_pNextTypeEntity)
			n++;
		o.push_back(n);
		for(CEntity *e = W.m_apFirstEntityTypes[t]; e; e = e->m_pNextTypeEntity)
			DumpEntity(o, t, e);
	}
	for(int i = 0; i < MAX_CLIENTS; i++)
		o.push_back(W.m_apCharacters[i] ? W.m_apCharacters[i]->GetCid() : -1);
	return CopyOut(o, pOut, Max);
}
}
