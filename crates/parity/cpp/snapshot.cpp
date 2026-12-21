// C ABI shims over the original engine/shared/snapshot.cpp.
//
// snapshot.cpp needs g_UuidManager, whose real definition
// (engine/shared/global_uuid_manager.cpp) pulls in the generated protocol
// registrations. To avoid that, and to avoid clashing with any other module
// that compiles snapshot.cpp or the UUID manager, the upstream snapshot code is
// included textually inside a private namespace together with a small test
// UUID manager. Only headers whose include guards are set beforehand stay
// global (base/, compression.h, protocolglue.h, std).
// base/math.h needs C++20 concepts and the parity build is C++17; snapshot.cpp
// uses nothing from it, so its include guard is set instead.
#define BASE_MATH_H
#include <base/dbg.h>
#include <base/mem.h>
#include <base/str.h>
#include <engine/shared/compression.h>
#include <generated/protocolglue.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <memory>
#include <optional>
#include <vector>

namespace cpp_snapshot_ns {
#include <engine/shared/uuid_manager.h>

// Test UUID scheme shared with crates/parity/tests/snapshot.rs: every id has a
// UUID, ids OFFSET_UUID .. OFFSET_UUID + TEST_NUM_UUIDS - 1 are registered.
enum
{
	TEST_NUM_UUIDS = 40
};

static CUuid TestUuid(int Id)
{
	CUuid Uuid;
	for(int i = 0; i < 16; i++)
		Uuid.m_aData[i] = (unsigned char)(((unsigned)Id * 2654435761u) >> ((i & 3) * 8)) ^ (unsigned char)(i * 37 + 1);
	return Uuid;
}

void UuidToInts(const CUuid &Uuid, int *pInts)
{
	for(int i = 0; i < UUID_INT_SIZE; i++)
	{
		const unsigned char *p = &Uuid.m_aData[i * 4];
		pInts[i] = (int)(((unsigned)p[0] << 24) | ((unsigned)p[1] << 16) | ((unsigned)p[2] << 8) | (unsigned)p[3]);
	}
}

CUuid UuidFromInts(const int *pInts)
{
	CUuid Uuid;
	for(int i = 0; i < UUID_INT_SIZE; i++)
	{
		unsigned v = pInts[i];
		Uuid.m_aData[i * 4 + 0] = v >> 24;
		Uuid.m_aData[i * 4 + 1] = v >> 16;
		Uuid.m_aData[i * 4 + 2] = v >> 8;
		Uuid.m_aData[i * 4 + 3] = v;
	}
	return Uuid;
}

CUuid CUuidManager::GetUuid(int Id) const
{
	return TestUuid(Id);
}

int CUuidManager::LookupUuid(CUuid Uuid) const
{
	for(int Id = OFFSET_UUID; Id < OFFSET_UUID + TEST_NUM_UUIDS; Id++)
	{
		CUuid Other = TestUuid(Id);
		if(memcmp(Other.m_aData, Uuid.m_aData, 16) == 0)
			return Id;
	}
	return UUID_UNKNOWN;
}

CUuidManager g_UuidManager;

static void SnapshotTestDbgMsg(const char *, const char *, ...) {}
#define dbg_msg SnapshotTestDbgMsg
#include <engine/shared/snapshot.cpp>
#include <engine/shared/sixup_translate_snapshot.cpp>
#undef dbg_msg

static std::unique_ptr<CSnapshotBuffer> Load(const unsigned char *pData, int Size)
{
	auto pBuf = std::make_unique<CSnapshotBuffer>();
	memset(pBuf->m_aData, 0, sizeof(pBuf->m_aData));
	memcpy(pBuf->m_aData, pData, Size);
	return pBuf;
}
} // namespace cpp_snapshot_ns

using namespace cpp_snapshot_ns;

extern "C" {
// CSnapshot on a copy of the given bytes in a zeroed CSnapshotBuffer.
unsigned cpp_snapshot_crc(const unsigned char *pData, int Size) { return Load(pData, Size)->AsSnapshot()->Crc(); }
int cpp_snapshot_is_valid(const unsigned char *pData, int Size, int ActualSize) { return Load(pData, Size)->AsSnapshot()->IsValid(ActualSize); }
int cpp_snapshot_get_item_index(const unsigned char *pData, int Size, int Key) { return Load(pData, Size)->AsSnapshot()->GetItemIndex(Key); }
int cpp_snapshot_get_item_size(const unsigned char *pData, int Size, int Index) { return Load(pData, Size)->AsSnapshot()->GetItemSize(Index); }
int cpp_snapshot_get_item_type(const unsigned char *pData, int Size, int Index) { return Load(pData, Size)->AsSnapshot()->GetItemType(Index); }
int cpp_snapshot_get_external_item_type(const unsigned char *pData, int Size, int InternalType) { return Load(pData, Size)->AsSnapshot()->GetExternalItemType(InternalType); }
// Byte offset of the found item's data from the snapshot start, or -1.
int cpp_snapshot_find_item(const unsigned char *pData, int Size, int Type, int Id)
{
	auto pBuf = Load(pData, Size);
	const void *p = pBuf->AsSnapshot()->FindItem(Type, Id);
	return p ? (int)((const unsigned char *)p - pBuf->m_aData) : -1;
}
// Invalidates item Index and writes the snapshot back.
void cpp_snapshot_invalidate_item(unsigned char *pData, int Size, int Index)
{
	auto pBuf = Load(pData, Size);
	pBuf->AsSnapshot()->InvalidateItem(Index);
	memcpy(pData, pBuf->m_aData, Size);
}

// CSnapshotBuilder
void *cpp_snapshot_builder_new() { return new CSnapshotBuilder; }
void cpp_snapshot_builder_free(void *p) { delete(CSnapshotBuilder *)p; }
void cpp_snapshot_builder_init(void *p, int Sixup) { ((CSnapshotBuilder *)p)->Init(Sixup != 0); }
void cpp_snapshot_builder_init7(void *p, const unsigned char *pData, int Size) { ((CSnapshotBuilder *)p)->Init7(Load(pData, Size)->AsSnapshot()); }
int cpp_snapshot_builder_new_item(void *p, int Type, int Id, const int *pData, int Size) { return ((CSnapshotBuilder *)p)->NewItem(Type, Id, pData, Size); }
// Returns 0 if null, else 1 and fills the item with Fill.
int cpp_snapshot_builder_new_item_raw(void *p, int Type, int Id, int Size, int Fill)
{
	int *pItem = (int *)((CSnapshotBuilder *)p)->NewItemRaw(Type, Id, Size);
	if(!pItem)
		return 0;
	for(int i = 0; i < Size / 4; i++)
		pItem[i] = Fill + i;
	return 1;
}
int cpp_snapshot_builder_find_item_index_by_key(void *p, int Key)
{
	std::optional<int> Index = ((CSnapshotBuilder *)p)->FindItemIndexByKey(Key);
	return Index ? *Index : -1;
}
int cpp_snapshot_builder_get_item_size(void *p, int Index) { return ((CSnapshotBuilder *)p)->GetItemSize(Index); }
int cpp_snapshot_builder_finish(void *p, unsigned char *pOut)
{
	auto pBuf = std::make_unique<CSnapshotBuffer>();
	int Size = ((CSnapshotBuilder *)p)->Finish(pBuf.get());
	memcpy(pOut, pBuf->m_aData, Size);
	return Size;
}
int cpp_snapshot_builder_finish_if_no_dropped_items(void *p, unsigned char *pOut)
{
	auto pBuf = std::make_unique<CSnapshotBuffer>();
	int Size = ((CSnapshotBuilder *)p)->FinishIfNoDroppedItems(pBuf.get());
	if(Size > 0)
		memcpy(pOut, pBuf->m_aData, Size);
	return Size;
}

// CSnapshotDelta
void *cpp_snapshot_delta_new() { return new CSnapshotDelta; }
void *cpp_snapshot_delta_clone(void *p) { return new CSnapshotDelta(*(CSnapshotDelta *)p); }
void cpp_snapshot_delta_free(void *p) { delete(CSnapshotDelta *)p; }
void cpp_snapshot_delta_set_staticsize(void *p, int Type, int Size) { ((CSnapshotDelta *)p)->SetStaticsize(Type, Size); }
unsigned long long cpp_snapshot_delta_get_data_rate(void *p, int Index) { return ((CSnapshotDelta *)p)->GetDataRate(Index); }
unsigned long long cpp_snapshot_delta_get_data_updates(void *p, int Index) { return ((CSnapshotDelta *)p)->GetDataUpdates(Index); }
void cpp_snapshot_delta_empty(void *p, int *pOut) { memcpy(pOut, ((CSnapshotDelta *)p)->EmptyDelta(), 3 * sizeof(int)); }
// pOut must hold 2 * MAX_SIZE bytes.
int cpp_snapshot_delta_create(void *p, const unsigned char *pFrom, int FromSize, const unsigned char *pTo, int ToSize, unsigned char *pOut)
{
	auto pF = Load(pFrom, FromSize);
	auto pT = Load(pTo, ToSize);
	auto pD = std::make_unique<CSnapshotDeltaBuffer>();
	int Size = ((CSnapshotDelta *)p)->CreateDelta(pF->AsSnapshot(), pT->AsSnapshot(), pD.get());
	memcpy(pOut, pD->m_aData, Size);
	return Size;
}
// The delta is copied into a zeroed CSnapshotDeltaBuffer. pOut must hold MAX_SIZE bytes.
int cpp_snapshot_delta_unpack(void *p, const unsigned char *pFrom, int FromSize, const unsigned char *pSrc, int SrcSize, unsigned char *pOut)
{
	auto pF = Load(pFrom, FromSize);
	auto pD = std::make_unique<CSnapshotDeltaBuffer>();
	memset(pD->m_aData, 0, sizeof(pD->m_aData));
	memcpy(pD->m_aData, pSrc, SrcSize);
	auto pTo = std::make_unique<CSnapshotBuffer>();
	int Size = ((CSnapshotDelta *)p)->UnpackDelta(pF->AsSnapshot(), pTo.get(), pD->m_aData, SrcSize);
	if(Size > 0)
		memcpy(pOut, pTo->m_aData, Size);
	return Size;
}

// CSnapshotStorage
void *cpp_snapshot_storage_new() { return new CSnapshotStorage; }
void cpp_snapshot_storage_free(void *p) { delete(CSnapshotStorage *)p; }
void cpp_snapshot_storage_add(void *p, int Tick, long long Tagtime, int Size, const unsigned char *pData, int AltSize, const unsigned char *pAlt)
{
	((CSnapshotStorage *)p)->Add(Tick, Tagtime, Size, pData, AltSize, pAlt);
}
void cpp_snapshot_storage_purge_until(void *p, int Tick) { ((CSnapshotStorage *)p)->PurgeUntil(Tick); }
void cpp_snapshot_storage_purge_all(void *p) { ((CSnapshotStorage *)p)->PurgeAll(); }
// Get(Tick); copies the snapshot (returned size) and the alt snapshot
// (*pAltSize bytes, -1 if null) out.
int cpp_snapshot_storage_get(void *p, int Tick, long long *pTagtime, unsigned char *pOut, unsigned char *pAltOut, int *pAltSize)
{
	const CSnapshotStorage *pStorage = (CSnapshotStorage *)p;
	int64_t Tagtime = 0;
	const CSnapshot *pSnap = nullptr, *pAlt = nullptr;
	int Size = pStorage->Get(Tick, &Tagtime, &pSnap, &pAlt);
	*pTagtime = Tagtime;
	*pAltSize = -1;
	if(Size < 0)
		return Size;
	memcpy(pOut, pSnap, Size);
	for(CSnapshotStorage::CHolder *pH = pStorage->m_pFirst; pH; pH = pH->m_pNext)
	{
		if(pH->m_Tick == Tick && pAlt)
		{
			*pAltSize = pH->m_AltSnapSize;
			memcpy(pAltOut, pAlt, pH->m_AltSnapSize);
		}
	}
	return Size;
}
// Writes (tick, snap size, alt size) per holder, first to last; returns the
// count, or -1 if the backward links disagree with the forward ones.
int cpp_snapshot_storage_dump(void *p, int *pOut, int Cap)
{
	const CSnapshotStorage *pStorage = (CSnapshotStorage *)p;
	int n = 0;
	for(CSnapshotStorage::CHolder *pH = pStorage->m_pFirst; pH && n < Cap; pH = pH->m_pNext, n++)
	{
		pOut[n * 3 + 0] = pH->m_Tick;
		pOut[n * 3 + 1] = pH->m_SnapSize;
		pOut[n * 3 + 2] = pH->m_AltSnapSize;
	}
	int m = 0;
	for(CSnapshotStorage::CHolder *pH = pStorage->m_pLast; pH; pH = pH->m_pPrev)
		m++;
	if(m != n || (n == 0) != (pStorage->m_pFirst == nullptr))
		return -1;
	return n;
}
}
