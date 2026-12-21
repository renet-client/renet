// C ABI shims over the original datafile / map / layers / collision code so
// crates/parity/tests/map.rs can compare the Rust port against it.
#include <base/dbg.h>
#include <base/fs.h>
#include <base/hash.h>
#include <base/io.h>
#include <base/log.h>
#include <base/mem.h>
#include <base/str.h>

#include <engine/shared/config.h>
#include <engine/shared/datafile.h>
#include <engine/shared/map.h>
#include <engine/shared/uuid_manager.h>
#include <engine/storage.h>

#include <antibot/antibot_data.h>

#include <game/collision.h>
#include <game/gamecore.h>
#include <game/layers.h>
#include <game/mapbugs.h>
#include <game/mapitems.h>
#include <game/mapitems_ex.h>

#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <vector>

// ---------------------------------------------------------------------------
// Weak fallbacks for symbols whose real definitions live in upstream files
// this module does not compile (config.cpp, gamecore.cpp, log.cpp, dbg.cpp).
// If another module lists those files, the strong definitions win.

__attribute__((weak)) CConfig g_Config;

__attribute__((weak)) void StrToInts(int *pInts, size_t NumInts, const char *pStr)
{
	dbg_assert(NumInts > 0, "StrToInts: NumInts invalid");
	const size_t StrSize = str_length(pStr) + 1;
	dbg_assert(StrSize <= NumInts * sizeof(int), "StrToInts: string truncated");

	for(size_t i = 0; i < NumInts; i++)
	{
		char aBuf[sizeof(int)] = {0, 0, 0, 0};
		for(size_t c = 0; c < sizeof(int) && i * sizeof(int) + c < StrSize; c++)
		{
			aBuf[c] = pStr[i * sizeof(int) + c];
		}
		pInts[i] = ((aBuf[0] + 128) << 24) | ((aBuf[1] + 128) << 16) | ((aBuf[2] + 128) << 8) | (aBuf[3] + 128);
	}
	pInts[NumInts - 1] &= 0xFFFFFF00;
}

__attribute__((weak)) bool IntsToStr(const int *pInts, size_t NumInts, char *pStr, size_t StrSize)
{
	dbg_assert(NumInts > 0, "IntsToStr: NumInts invalid");
	dbg_assert(StrSize >= NumInts * sizeof(int), "IntsToStr: StrSize invalid");

	size_t StrIndex = 0;
	for(size_t IntIndex = 0; IntIndex < NumInts; IntIndex++)
	{
		const int CurrentInt = pInts[IntIndex];
		pStr[StrIndex] = ((CurrentInt >> 24) & 0xff) - 128;
		StrIndex++;
		pStr[StrIndex] = ((CurrentInt >> 16) & 0xff) - 128;
		StrIndex++;
		pStr[StrIndex] = ((CurrentInt >> 8) & 0xff) - 128;
		StrIndex++;
		pStr[StrIndex] = (CurrentInt & 0xff) - 128;
		StrIndex++;
	}
	pStr[StrIndex - 1] = '\0';

	if(str_utf8_check(pStr))
	{
		return true;
	}
	pStr[0] = '\0';
	return false;
}

// Logging is not part of the compared behaviour; silence it.
__attribute__((weak)) void log_log(LEVEL, const char *, const char *, ...) {}
__attribute__((weak)) void log_log_v(LEVEL, const char *, const char *, va_list) {}
__attribute__((weak)) void dbg_msg(const char *, const char *, ...) {}

// ---------------------------------------------------------------------------
// Minimal storage: every path is opened as given.

class CShimStorage : public IStorage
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

static CShimStorage s_Storage;

extern "C" {

// ---------------------------------------------------------------------------
// UUIDs

int cpp_map_uuid_num() { return g_UuidManager.NumUuids(); }
void cpp_map_uuid_get(int Id, unsigned char *pOut)
{
	CUuid Uuid = g_UuidManager.GetUuid(Id);
	mem_copy(pOut, Uuid.m_aData, 16);
}
const char *cpp_map_uuid_name(int Id) { return g_UuidManager.GetName(Id); }
int cpp_map_uuid_lookup(const unsigned char *pUuid)
{
	CUuid Uuid;
	mem_copy(Uuid.m_aData, pUuid, 16);
	return g_UuidManager.LookupUuid(Uuid);
}
int cpp_map_mapitemtype_test() { return MAPITEMTYPE_TEST; }

// ---------------------------------------------------------------------------
// CDataFileReader and CMap share the same accessor set.

void *cpp_map_df_open(const char *pPath)
{
	CDataFileReader *pReader = new CDataFileReader;
	if(!pReader->Open(&s_Storage, pPath, IStorage::TYPE_ABSOLUTE))
	{
		delete pReader;
		return nullptr;
	}
	return pReader;
}
void *cpp_map_map_load(const char *pPath)
{
	CMap *pMap = new CMap;
	if(!pMap->Load(&s_Storage, pPath, IStorage::TYPE_ABSOLUTE))
	{
		delete pMap;
		return nullptr;
	}
	return pMap;
}
void cpp_map_df_close(void *p) { delete static_cast<CDataFileReader *>(p); }
void cpp_map_map_close(void *p) { delete static_cast<CMap *>(p); }

#define ACCESSORS(PREFIX, TYPE) \
	int PREFIX##_num_items(void *p) { return static_cast<TYPE *>(p)->NumItems(); } \
	int PREFIX##_num_data(void *p) { return static_cast<TYPE *>(p)->NumData(); } \
	int PREFIX##_item_size(void *p, int Index) { return static_cast<TYPE *>(p)->GetItemSize(Index); } \
	const int *PREFIX##_get_item(void *p, int Index, int *pType, int *pId, unsigned char *pUuid) \
	{ \
		CUuid Uuid; \
		const int *pItem = static_cast<const int *>(static_cast<TYPE *>(p)->GetItem(Index, pType, pId, &Uuid)); \
		mem_copy(pUuid, Uuid.m_aData, 16); \
		return pItem; \
	} \
	void PREFIX##_get_type(void *p, int Type, int *pStart, int *pNum) { static_cast<TYPE *>(p)->GetType(Type, pStart, pNum); } \
	int PREFIX##_find_item_index(void *p, int Type, int Id) { return static_cast<TYPE *>(p)->FindItemIndex(Type, Id); } \
	const void *PREFIX##_find_item(void *p, int Type, int Id) { return static_cast<TYPE *>(p)->FindItem(Type, Id); } \
	int PREFIX##_data_size(void *p, int Index) { return static_cast<TYPE *>(p)->GetDataSize(Index); } \
	const void *PREFIX##_get_data(void *p, int Index, int Swapped) \
	{ \
		return Swapped ? static_cast<TYPE *>(p)->GetDataSwapped(Index) : static_cast<TYPE *>(p)->GetData(Index); \
	} \
	const char *PREFIX##_get_data_string(void *p, int Index) { return static_cast<TYPE *>(p)->GetDataString(Index); } \
	void PREFIX##_unload_data(void *p, int Index) { static_cast<TYPE *>(p)->UnloadData(Index); } \
	unsigned PREFIX##_crc(void *p) { return static_cast<TYPE *>(p)->Crc(); } \
	int PREFIX##_size(void *p) { return static_cast<TYPE *>(p)->Size(); } \
	void PREFIX##_sha256(void *p, unsigned char *pOut) \
	{ \
		SHA256_DIGEST D = static_cast<TYPE *>(p)->Sha256(); \
		mem_copy(pOut, D.data, sizeof(D.data)); \
	} \
	const char *PREFIX##_full_name(void *p) { return static_cast<TYPE *>(p)->FullName(); } \
	const char *PREFIX##_base_name(void *p) { return static_cast<TYPE *>(p)->BaseName(); } \
	const char *PREFIX##_path(void *p) { return static_cast<TYPE *>(p)->Path(); }

ACCESSORS(cpp_map_df, CDataFileReader)
ACCESSORS(cpp_map_map, CMap)
#undef ACCESSORS

// ---------------------------------------------------------------------------
// CDataFileWriter

void *cpp_map_dfw_open(const char *pPath)
{
	CDataFileWriter *pWriter = new CDataFileWriter;
	if(!pWriter->Open(&s_Storage, pPath, IStorage::TYPE_ABSOLUTE))
	{
		delete pWriter;
		return nullptr;
	}
	return pWriter;
}
int cpp_map_dfw_add_item(void *p, int Type, int Id, int Size, const void *pData, const unsigned char *pUuid)
{
	CUuid Uuid;
	if(pUuid)
		mem_copy(Uuid.m_aData, pUuid, 16);
	return static_cast<CDataFileWriter *>(p)->AddItem(Type, Id, Size, pData, pUuid ? &Uuid : nullptr);
}
int cpp_map_dfw_add_data(void *p, int Size, const void *pData, int Best)
{
	return static_cast<CDataFileWriter *>(p)->AddData(Size, pData, Best ? CDataFileWriter::COMPRESSION_BEST : CDataFileWriter::COMPRESSION_DEFAULT);
}
int cpp_map_dfw_add_data_string(void *p, const char *pStr) { return static_cast<CDataFileWriter *>(p)->AddDataString(pStr); }
void cpp_map_dfw_finish(void *p)
{
	CDataFileWriter *pWriter = static_cast<CDataFileWriter *>(p);
	pWriter->Finish();
	delete pWriter;
}

// ---------------------------------------------------------------------------
// CLayers + CCollision over a loaded CMap

struct CShimWorld
{
	CMap *m_pMap;
	CLayers m_Layers;
	CCollision m_Collision;
	unsigned char m_aSwitchActive[256];
};

void *cpp_map_world_new(void *pMap, int GameOnly, int InitSkip)
{
	CShimWorld *pWorld = new CShimWorld;
	pWorld->m_pMap = static_cast<CMap *>(pMap);
	pWorld->m_Layers.Init(pWorld->m_pMap, GameOnly != 0, InitSkip != 0);
	pWorld->m_Collision.Init(&pWorld->m_Layers);
	mem_zero(pWorld->m_aSwitchActive, sizeof(pWorld->m_aSwitchActive));
	return pWorld;
}
void cpp_map_world_free(void *p) { delete static_cast<CShimWorld *>(p); }

static CShimWorld *W(void *p) { return static_cast<CShimWorld *>(p); }
static const CCollision &C(void *p) { return W(p)->m_Collision; }

static int ItemIndexOf(CShimWorld *pWorld, const void *pItem)
{
	if(!pItem)
		return -1;
	for(int i = 0; i < pWorld->m_pMap->NumItems(); i++)
		if(pWorld->m_pMap->GetItem(i) == pItem)
			return i;
	return -2;
}

// Which: 0 game group, 1 game layer, 2 tele, 3 speedup, 4 front, 5 switch, 6 tune
int cpp_map_world_layer_item(void *p, int Which)
{
	CLayers &L = W(p)->m_Layers;
	const void *apItems[] = {L.GameGroup(), L.GameLayer(), L.TeleLayer(), L.SpeedupLayer(), L.FrontLayer(), L.SwitchLayer(), L.TuneLayer()};
	return ItemIndexOf(W(p), apItems[Which]);
}
void cpp_map_world_layers_info(void *p, int *pOut)
{
	CLayers &L = W(p)->m_Layers;
	pOut[0] = L.NumGroups();
	pOut[1] = L.NumLayers();
}
int cpp_map_world_layer_get(void *p, int Index) { return ItemIndexOf(W(p), W(p)->m_Layers.GetLayer(Index)); }
int cpp_map_world_group_get(void *p, int Index) { return ItemIndexOf(W(p), W(p)->m_Layers.GetGroup(Index)); }

void cpp_map_world_info(void *p, int *pOut)
{
	const CCollision &Col = C(p);
	pOut[0] = Col.GetWidth();
	pOut[1] = Col.GetHeight();
	pOut[2] = Col.m_HighestSwitchNumber;
	pOut[3] = Col.GameLayer() != nullptr;
	pOut[4] = Col.TeleLayer() != nullptr;
	pOut[5] = Col.SpeedupLayer() != nullptr;
	pOut[6] = Col.FrontLayer() != nullptr;
	pOut[7] = Col.SwitchLayer() != nullptr;
	pOut[8] = Col.TuneLayer() != nullptr;
}

void cpp_map_world_set_switch_active(void *p, int Number, int Active) { W(p)->m_aSwitchActive[Number & 255] = Active; }
static bool SwitchActive(unsigned char Number, void *pUser) { return static_cast<CShimWorld *>(pUser)->m_aSwitchActive[Number]; }

int cpp_map_col_check_point(void *p, float x, float y) { return C(p).CheckPoint(x, y); }
int cpp_map_col_get_collision_at(void *p, float x, float y) { return C(p).GetCollisionAt(x, y); }
int cpp_map_col_get_front_collision_at(void *p, float x, float y) { return C(p).GetFrontCollisionAt(x, y); }
int cpp_map_col_get_tile(void *p, int x, int y) { return C(p).GetTile(x, y); }
int cpp_map_col_get_front_tile(void *p, int x, int y) { return C(p).GetFrontTile(x, y); }
int cpp_map_col_is_solid(void *p, int x, int y) { return C(p).IsSolid(x, y); }
int cpp_map_col_is_no_laser(void *p, int x, int y) { return C(p).IsNoLaser(x, y); }
int cpp_map_col_is_front_no_laser(void *p, int x, int y) { return C(p).IsFrontNoLaser(x, y); }
int cpp_map_col_get_index_xy(void *p, int x, int y) { return C(p).GetIndex(x, y); }
int cpp_map_col_get_front_index_xy(void *p, int x, int y) { return C(p).GetFrontIndex(x, y); }
int cpp_map_col_get_index_vec(void *p, float px, float py, float x, float y) { return C(p).GetIndex(vec2(px, py), vec2(x, y)); }
int cpp_map_col_get_pure_map_index(void *p, float x, float y) { return C(p).GetPureMapIndex(x, y); }
int cpp_map_col_get_map_index(void *p, float x, float y) { return C(p).GetMapIndex(vec2(x, y)); }
int cpp_map_col_entity(void *p, int x, int y, int Layer) { return C(p).Entity(x, y, Layer); }
int cpp_map_col_is_through(void *p, int x, int y, int ox, int oy, float x0, float y0, float x1, float y1)
{
	return C(p).IsThrough(x, y, ox, oy, vec2(x0, y0), vec2(x1, y1));
}
int cpp_map_col_is_hook_blocker(void *p, int x, int y, float x0, float y0, float x1, float y1)
{
	return C(p).IsHookBlocker(x, y, vec2(x0, y0), vec2(x1, y1));
}

// Which: 0 IntersectLine, 1 TeleHook, 2 TeleWeapon, 3 NoLaser, 4 NoLaserNoWalls, 5 Air
// Flags: bit0 pass pTeleNr, bit1 old tele config, bit2 pass out pointers
int cpp_map_col_intersect(void *p, int Which, float x0, float y0, float x1, float y1, int Flags, float *pOut, int *pTeleNr)
{
	vec2 Col(-12345.0f, -12345.0f), Before(-12345.0f, -12345.0f);
	vec2 *pCol = (Flags & 4) ? &Col : nullptr;
	vec2 *pBefore = (Flags & 4) ? &Before : nullptr;
	int *pTele = (Flags & 1) ? pTeleNr : nullptr;
	g_Config.m_SvOldTeleportHook = (Flags & 2) ? 1 : 0;
	g_Config.m_SvOldTeleportWeapons = (Flags & 2) ? 1 : 0;
	int Result = 0;
	const vec2 P0(x0, y0), P1(x1, y1);
	switch(Which)
	{
	case 0: Result = C(p).IntersectLine(P0, P1, pCol, pBefore); break;
	case 1: Result = C(p).IntersectLineTeleHook(P0, P1, pCol, pBefore, pTele); break;
	case 2: Result = C(p).IntersectLineTeleWeapon(P0, P1, pCol, pBefore, pTele); break;
	case 3: Result = C(p).IntersectNoLaser(P0, P1, pCol, pBefore); break;
	case 4: Result = C(p).IntersectNoLaserNoWalls(P0, P1, pCol, pBefore); break;
	case 5: Result = C(p).IntersectAir(P0, P1, pCol, pBefore); break;
	}
	pOut[0] = Col.x;
	pOut[1] = Col.y;
	pOut[2] = Before.x;
	pOut[3] = Before.y;
	return Result;
}

void cpp_map_col_move_point(void *p, float *pPos, float *pVel, float Elasticity, int *pBounces)
{
	vec2 Pos(pPos[0], pPos[1]), Vel(pVel[0], pVel[1]);
	C(p).MovePoint(&Pos, &Vel, Elasticity, pBounces);
	pPos[0] = Pos.x;
	pPos[1] = Pos.y;
	pVel[0] = Vel.x;
	pVel[1] = Vel.y;
}
void cpp_map_col_move_box(void *p, float *pPos, float *pVel, float sx, float sy, float ex, float ey, int *pGrounded)
{
	vec2 Pos(pPos[0], pPos[1]), Vel(pVel[0], pVel[1]);
	bool Grounded = false;
	C(p).MoveBox(&Pos, &Vel, vec2(sx, sy), vec2(ex, ey), pGrounded ? &Grounded : nullptr);
	if(pGrounded)
		*pGrounded = Grounded;
	pPos[0] = Pos.x;
	pPos[1] = Pos.y;
	pVel[0] = Vel.x;
	pVel[1] = Vel.y;
}
int cpp_map_col_test_box(void *p, float x, float y, float sx, float sy) { return C(p).TestBox(vec2(x, y), vec2(sx, sy)); }
int cpp_map_col_is_on_ground(void *p, float x, float y, float Size) { return C(p).IsOnGround(vec2(x, y), Size); }
int cpp_map_col_move_restrictions(void *p, int UseSwitch, float x, float y, float Distance, int Override)
{
	return C(p).GetMoveRestrictions(UseSwitch ? SwitchActive : nullptr, p, vec2(x, y), Distance, Override);
}
int cpp_map_col_mover_speed(void *p, int x, int y, float *pOut)
{
	vec2 Speed(-1.0f, -1.0f);
	int r = C(p).MoverSpeed(x, y, &Speed);
	pOut[0] = Speed.x;
	pOut[1] = Speed.y;
	return r;
}
int cpp_map_col_has_hook_tele_ins(void *p, int Old)
{
	g_Config.m_SvOldTeleportHook = Old;
	return C(p).HasHookTeleIns();
}
int cpp_map_col_get_map_indices(void *p, float px, float py, float x, float y, unsigned Max, int *pOut, int Cap)
{
	std::vector<int> v = C(p).GetMapIndices(vec2(px, py), vec2(x, y), Max);
	for(int i = 0; i < (int)v.size() && i < Cap; i++)
		pOut[i] = v[i];
	return v.size();
}
void cpp_map_col_get_pos(void *p, int Index, float *pOut)
{
	vec2 v = C(p).GetPos(Index);
	pOut[0] = v.x;
	pOut[1] = v.y;
}
void cpp_map_col_get_speedup(void *p, int Index, float *pDir, int *pInts)
{
	vec2 Dir(-7.0f, -7.0f);
	int Force = -7, MaxSpeed = -7, Type = -7;
	C(p).GetSpeedup(Index, &Dir, &Force, &MaxSpeed, &Type);
	pDir[0] = Dir.x;
	pDir[1] = Dir.y;
	pInts[0] = Force;
	pInts[1] = MaxSpeed;
	pInts[2] = Type;
}
void cpp_map_col_get_door_tile(void *p, int Index, int *pOut)
{
	CDoorTile Door;
	C(p).GetDoorTile(Index, &Door);
	pOut[0] = Door.m_Index;
	pOut[1] = Door.m_Flags;
	pOut[2] = Door.m_Number;
}
void cpp_map_col_set_collision_at(void *p, float x, float y, int Index) { W(p)->m_Collision.SetCollisionAt(x, y, Index); }
void cpp_map_col_set_door_collision_at(void *p, float x, float y, int Type, int Flags, int Number)
{
	W(p)->m_Collision.SetDoorCollisionAt(x, y, Type, Flags, Number);
}

// Index queries. Which:
// 0 TileExists 1 TileExistsNext 2 GetTileIndex 3 GetFrontTileIndex 4 GetTileFlags
// 5 GetFrontTileFlags 6 IsTeleport 7 IsEvilTeleport 8 IsCheckTeleport
// 9 IsCheckEvilTeleport 10 IsTeleportWeapon 11 IsTeleportHook 12 IsTeleCheckpoint
// 13 IsSpeedup 14 IsTune 15 GetSwitchType 16 GetSwitchNumber 17 GetSwitchDelay
// 18 IsWallJump 19 IsTimeCheckpoint 20 IsFrontTimeCheckpoint
int cpp_map_col_index_query(void *p, int Which, int Index)
{
	const CCollision &Col = C(p);
	switch(Which)
	{
	case 0: return Col.TileExists(Index);
	case 1: return Col.TileExistsNext(Index);
	case 2: return Col.GetTileIndex(Index);
	case 3: return Col.GetFrontTileIndex(Index);
	case 4: return Col.GetTileFlags(Index);
	case 5: return Col.GetFrontTileFlags(Index);
	case 6: return Col.IsTeleport(Index);
	case 7: return Col.IsEvilTeleport(Index);
	case 8: return Col.IsCheckTeleport(Index);
	case 9: return Col.IsCheckEvilTeleport(Index);
	case 10: return Col.IsTeleportWeapon(Index);
	case 11: return Col.IsTeleportHook(Index);
	case 12: return Col.IsTeleCheckpoint(Index);
	case 13: return Col.IsSpeedup(Index);
	case 14: return Col.IsTune(Index);
	case 15: return Col.GetSwitchType(Index);
	case 16: return Col.GetSwitchNumber(Index);
	case 17: return Col.GetSwitchDelay(Index);
	case 18: return Col.IsWallJump(Index);
	case 19: return Col.IsTimeCheckpoint(Index);
	case 20: return Col.IsFrontTimeCheckpoint(Index);
	}
	return -999;
}

// Teleporter lists. Kind: 0 ins 1 outs 2 checkouts 3 others. Returns count, writes up to Cap positions.
int cpp_map_col_tele_list(void *p, int Kind, int Number, float *pOut, int Cap)
{
	CCollision &Col = W(p)->m_Collision;
	const std::vector<vec2> *pList = nullptr;
	switch(Kind)
	{
	case 0: pList = &Col.TeleIns(Number); break;
	case 1: pList = &Col.TeleOuts(Number); break;
	case 2: pList = &Col.TeleCheckOuts(Number); break;
	default: pList = &Col.TeleOthers(Number); break;
	}
	for(int i = 0; i < (int)pList->size() && i < Cap; i++)
	{
		pOut[2 * i] = (*pList)[i].x;
		pOut[2 * i + 1] = (*pList)[i].y;
	}
	return pList->size();
}
void cpp_map_col_tele_all_get(void *p, int Number, int Offset, float *pOut)
{
	vec2 v = W(p)->m_Collision.TeleAllGet(Number, Offset);
	pOut[0] = v.x;
	pOut[1] = v.y;
}
int cpp_map_col_tele_all_size(void *p, int Number) { return W(p)->m_Collision.TeleAllSize(Number); }

// FillAntibot: copies Width*Height bytes into pOut (which must be large enough).
int cpp_map_col_fill_antibot(void *p, unsigned char *pOut, int Cap)
{
	CAntibotMapData Data;
	C(p).FillAntibot(&Data);
	const int n = Data.m_Width * Data.m_Height;
	for(int i = 0; i < n && i < Cap; i++)
		pOut[i] = Data.m_pTiles[i];
	free(Data.m_pTiles);
	return n;
}

void cpp_map_clamp_vel(int MoveRestriction, float *pVel)
{
	vec2 v = ClampVel(MoveRestriction, vec2(pVel[0], pVel[1]));
	pVel[0] = v.x;
	pVel[1] = v.y;
}
void cpp_map_through_offset(float x0, float y0, float x1, float y1, int *pOut)
{
	ThroughOffset(vec2(x0, y0), vec2(x1, y1), &pOut[0], &pOut[1]);
}

// ---------------------------------------------------------------------------
// mapitems free functions. Which:
// 0 IsValidGameTile 1 IsValidFrontTile 2 IsValidTeleTile 3 IsTeleTileCheckpoint
// 4 IsTeleTileNumberUsed(false) 5 IsTeleTileNumberUsed(true) 6 IsTeleTileNumberUsedAny
// 7 IsValidSpeedupTile 8 IsValidSwitchTile 9 IsSwitchTileFlagsUsed 10 IsSwitchTileNumberUsed
// 11 IsSwitchTileDelayUsed 12 IsValidTuneTile 13 IsValidEntity 14 IsRotatableTile 15 IsCreditsTile
int cpp_map_tile_fn(int Which, int Index)
{
	switch(Which)
	{
	case 0: return IsValidGameTile(Index);
	case 1: return IsValidFrontTile(Index);
	case 2: return IsValidTeleTile(Index);
	case 3: return IsTeleTileCheckpoint(Index);
	case 4: return IsTeleTileNumberUsed(Index, false);
	case 5: return IsTeleTileNumberUsed(Index, true);
	case 6: return IsTeleTileNumberUsedAny(Index);
	case 7: return IsValidSpeedupTile(Index);
	case 8: return IsValidSwitchTile(Index);
	case 9: return IsSwitchTileFlagsUsed(Index);
	case 10: return IsSwitchTileNumberUsed(Index);
	case 11: return IsSwitchTileDelayUsed(Index);
	case 12: return IsValidTuneTile(Index);
	case 13: return IsValidEntity(Index);
	case 14: return IsRotatableTile(Index);
	case 15: return IsCreditsTile(Index);
	}
	return -999;
}
int cpp_map_pack_color(const int *pColor)
{
	CColor Color(pColor[0], pColor[1], pColor[2], pColor[3]);
	return PackColor(Color);
}
void cpp_map_unpack_color(int Packed, int *pOut)
{
	CColor Color = UnpackColor(Packed);
	pOut[0] = Color.r;
	pOut[1] = Color.g;
	pOut[2] = Color.b;
	pOut[3] = Color.a;
}
void cpp_map_rotate_points(int cx, int cy, int *pPoints, int Num, float Rotation)
{
	RotatePoints(ivec2(cx, cy), reinterpret_cast<ivec2 *>(pPoints), Num, Rotation);
}
void cpp_map_env_color_value(const int *pValues, float *pOut)
{
	CEnvPoint Point;
	mem_copy(Point.m_aValues, pValues, sizeof(Point.m_aValues));
	ColorRGBA c = Point.ColorValue();
	pOut[0] = c.r;
	pOut[1] = c.g;
	pOut[2] = c.b;
	pOut[3] = c.a;
}
void cpp_map_env_set_color_value(const float *pColor, int *pOut)
{
	CEnvPoint Point;
	Point.SetColorValue(ColorRGBA(pColor[0], pColor[1], pColor[2], pColor[3]));
	mem_copy(pOut, Point.m_aValues, sizeof(Point.m_aValues));
}
int cpp_map_fixed_from_seconds(float Seconds) { return CFixedTime::FromSeconds(Seconds).GetInternal(); }
float cpp_map_fixed_as_seconds(int Fixed) { return CFixedTime(Fixed).AsSeconds(); }

int cpp_map_ints_to_str(const int *pInts, int Num, char *pOut, int OutSize) { return IntsToStr(pInts, Num, pOut, OutSize); }
void cpp_map_str_to_ints(int *pInts, int Num, const char *pStr) { StrToInts(pInts, Num, pStr); }

// ---------------------------------------------------------------------------
// CMapBugs

int cpp_map_bugs_contains(const char *pName, int Size, const unsigned char *pSha256, const char *pUpdate, int *pUpdateResult)
{
	SHA256_DIGEST Sha;
	mem_copy(Sha.data, pSha256, sizeof(Sha.data));
	CMapBugs Bugs = CMapBugs::Create(pName, Size, Sha);
	*pUpdateResult = -1;
	if(pUpdate)
		*pUpdateResult = (int)Bugs.Update(pUpdate);
	return Bugs.Contains(BUG_GRENADE_DOUBLEEXPLOSION);
}
}
