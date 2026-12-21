// Parity shim for the `net` module (crates/parity/tests/net.rs).
//
// The networking sources are #included here (not listed in net.list) with
// three calls redirected so the tests can drive them deterministically:
//   time_get()           -> fake clock (or the real steady clock)
//   secure_random_fill() -> deterministic byte stream (or the real one)
//   net_udp_send/recv    -> capture / injection queue (or the real socket)
// base/net.cpp itself is compiled unchanged from net.list.

#include <base/dbg.h>
#include <base/log.h>
#include <base/mem.h>
#include <base/net.h>
#include <base/secure.h>
#include <base/str.h>
#include <base/time.h>
#include <engine/shared/config.h>
#include <engine/shared/huffman.h>
#include <engine/shared/protocol7.h>
#include <engine/shared/protocolglue.h>
#include <engine/shared/ringbuffer.h>
#include <engine/shared/stun.h>

#include <algorithm>
#include <array>
#include <chrono>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <deque>
#include <optional>
#include <vector>

__attribute__((weak)) CConfig g_Config;
__attribute__((weak)) void dbg_msg(const char *, const char *, ...) {}
__attribute__((weak)) void log_log(LEVEL, const char *, const char *, ...) {}

static bool gs_Fake = false;
static int64_t gs_FakeNow = 0;
static uint64_t gs_RandState = 0;

struct SPacket
{
	NETADDR m_Addr;
	std::vector<unsigned char> m_Data;
};
static std::vector<SPacket> gs_Sent;
static std::deque<SPacket> gs_Incoming;
static unsigned char gs_aRecvBuf[1400];

static int64_t cpp_net_time_get_hook()
{
	if(gs_Fake)
		return gs_FakeNow;
	return std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

static void cpp_net_random_fill_hook(void *pBytes, unsigned Length)
{
	if(!gs_Fake)
	{
		secure_random_fill(pBytes, Length);
		return;
	}
	unsigned char *p = (unsigned char *)pBytes;
	for(unsigned i = 0; i < Length; i++)
	{
		gs_RandState = gs_RandState * 6364136223846793005ULL + 1442695040888963407ULL;
		p[i] = (unsigned char)(gs_RandState >> 56);
	}
}

static int cpp_net_udp_send_hook(NETSOCKET Sock, const NETADDR *pAddr, const void *pData, int Size)
{
	if(!gs_Fake)
		return net_udp_send(Sock, pAddr, pData, Size);
	SPacket P;
	P.m_Addr = *pAddr;
	P.m_Data.assign((const unsigned char *)pData, (const unsigned char *)pData + Size);
	gs_Sent.push_back(std::move(P));
	return Size;
}

static int cpp_net_udp_recv_hook(NETSOCKET Sock, NETADDR *pAddr, unsigned char **ppData)
{
	if(!gs_Fake)
		return net_udp_recv(Sock, pAddr, ppData);
	// like net_udp_recv, empty datagrams are skipped
	while(!gs_Incoming.empty() && gs_Incoming.front().m_Data.empty())
		gs_Incoming.pop_front();
	if(gs_Incoming.empty())
		return 0;
	SPacket P = std::move(gs_Incoming.front());
	gs_Incoming.pop_front();
	int Size = std::min((int)P.m_Data.size(), (int)sizeof(gs_aRecvBuf));
	mem_copy(gs_aRecvBuf, P.m_Data.data(), Size);
	*pAddr = P.m_Addr;
	*ppData = gs_aRecvBuf;
	return Size;
}

#define private public
#define class struct
#include <engine/shared/network.h>
#undef class
#undef private

#define time_get cpp_net_time_get_hook
#define secure_random_fill cpp_net_random_fill_hook
#define net_udp_send cpp_net_udp_send_hook
#define net_udp_recv cpp_net_udp_recv_hook
#include <engine/shared/network.cpp>
#include <engine/shared/network_client.cpp>
#include <engine/shared/network_conn.cpp>
#include <engine/shared/network_stun.cpp>
#include <engine/shared/stun.cpp>
#undef time_get
#undef secure_random_fill
#undef net_udp_send
#undef net_udp_recv

static_assert(sizeof(CNetChunkResend) == 40, "CNetChunkResend size assumed by the Rust resend buffer");
static_assert(CRingBufferBase::ITEM_SIZE == 24, "CItem size assumed by the Rust resend buffer");
static_assert(sizeof(NETADDR) == 24, "NETADDR layout");

extern "C" {

// ---- environment ----

void cpp_net_fake(int On, uint64_t Seed)
{
	gs_Fake = On != 0;
	gs_RandState = Seed;
	gs_Sent.clear();
	gs_Incoming.clear();
	CNetBase::Init();
}

void cpp_net_set_time(int64_t Now) { gs_FakeNow = Now; }

void cpp_net_set_config(int Timeout, int Protection, int ResendPerSec)
{
	g_Config.m_ConnTimeout = Timeout;
	g_Config.m_ConnTimeoutProtection = Protection;
	g_Config.m_ConnResendRequestsPerSecond = ResendPerSec;
	g_Config.m_Debug = 0;
}

void cpp_net_push_recv(const NETADDR *pAddr, const unsigned char *pData, int Size)
{
	SPacket P;
	P.m_Addr = *pAddr;
	P.m_Data.assign(pData, pData + Size);
	gs_Incoming.push_back(std::move(P));
}

// Serialises and clears the captured packets: per packet the 24-byte
// NETADDR, a 4-byte little-endian length and the data.
int cpp_net_take_sent(unsigned char *pOut, int Cap)
{
	int w = 0;
	for(const auto &P : gs_Sent)
	{
		int Need = (int)sizeof(NETADDR) + 4 + (int)P.m_Data.size();
		if(w + Need > Cap)
			return -1;
		mem_copy(pOut + w, &P.m_Addr, sizeof(NETADDR));
		w += sizeof(NETADDR);
		int Len = P.m_Data.size();
		mem_copy(pOut + w, &Len, 4);
		w += 4;
		mem_copy(pOut + w, P.m_Data.data(), Len);
		w += Len;
	}
	gs_Sent.clear();
	return w;
}

// ---- base/net.cpp addresses ----

int cpp_net_addr_from_str(const char *pStr, NETADDR *pOut) { return net_addr_from_str(pOut, pStr); }
void cpp_net_addr_str(const NETADDR *pAddr, int AddPort, char *pOut, int Size) { net_addr_str(pAddr, pOut, Size, AddPort != 0); }
void cpp_net_addr_url_str(const NETADDR *pAddr, int AddPort, char *pOut, int Size) { net_addr_url_str(pAddr, pOut, Size, AddPort != 0); }
int cpp_net_addr_from_url(const char *pStr, NETADDR *pOut, char *pHost, int HostSize) { return net_addr_from_url(pOut, pStr, pHost, HostSize); }
int cpp_net_addr_comp(const NETADDR *a, const NETADDR *b) { return net_addr_comp(a, b); }
int cpp_net_addr_comp_noport(const NETADDR *a, const NETADDR *b) { return net_addr_comp_noport(a, b); }
int cpp_net_addr_is_local(const NETADDR *a) { return net_addr_is_local(a); }
int cpp_net_host_lookup(const char *pHost, NETADDR *pOut, int Types) { return net_host_lookup(pHost, pOut, Types); }
int cpp_net_addr_from_url_lookup(const char *pStr, NETADDR *pOut, int Types) { return net_addr_from_url_lookup(pOut, pStr, Types); }

// ---- network.cpp ----

int cpp_net_chunk_header_pack(int Flags, int Size, int Seq, int Split, unsigned char *pOut)
{
	CNetChunkHeader H;
	H.m_Flags = Flags;
	H.m_Size = Size;
	H.m_Sequence = Seq;
	return H.Pack(pOut, Split) - pOut;
}

int cpp_net_chunk_header_unpack(unsigned char *pData, int Split, int *pOut)
{
	CNetChunkHeader H;
	int Len = H.Unpack(pData, Split) - pData;
	pOut[0] = H.m_Flags;
	pOut[1] = H.m_Size;
	pOut[2] = H.m_Sequence;
	return Len;
}

int cpp_net_is_seq_in_backroom(int Seq, int Ack) { return CNetBase::IsSeqInBackroom(Seq, Ack); }

// pInfo: [0]=sixup in/out [1]=flags [2]=ack [3]=num_chunks [4]=data_size
// [5]=security token [6]=response token [7]=decompressed
// WantTokens=0 passes no security token pointer (the response token pointer is
// always given: UnpackPacket dereferences it for control packets).
int cpp_net_unpack_packet(unsigned char *pBuf, int Size, int AllowDecompression, int WantTokens, int *pInfo, unsigned char *pData, unsigned char *pExtra)
{
	CNetPacketConstruct Packet;
	mem_zero(&Packet, sizeof(Packet));
	bool Sixup = pInfo[0] != 0;
	SECURITY_TOKEN Sec = 0x5EC5EC, Resp = 0x5E5E5E;
	bool Decompressed = false;
	int r = CNetBase::UnpackPacket(pBuf, Size, &Packet, Sixup, AllowDecompression != 0, WantTokens ? &Sec : nullptr, &Resp, &Decompressed);
	pInfo[0] = Sixup;
	pInfo[1] = Packet.m_Flags;
	pInfo[2] = Packet.m_Ack;
	pInfo[3] = Packet.m_NumChunks;
	pInfo[4] = Packet.m_DataSize;
	pInfo[5] = Sec;
	pInfo[6] = Resp;
	pInfo[7] = Decompressed;
	if(r == 0 && Packet.m_DataSize > 0)
		mem_copy(pData, Packet.m_aChunkData, Packet.m_DataSize);
	mem_copy(pExtra, Packet.m_aExtraData, 4);
	return r;
}

void cpp_net_send_packet(const NETADDR *pAddr, int Flags, int Ack, int NumChunks, const unsigned char *pData, int Size, int SecurityToken, int Sixup)
{
	CNetPacketConstruct Packet;
	mem_zero(&Packet, sizeof(Packet));
	Packet.m_Flags = Flags;
	Packet.m_Ack = Ack;
	Packet.m_NumChunks = NumChunks;
	Packet.m_DataSize = Size;
	mem_copy(Packet.m_aChunkData, pData, Size);
	NETADDR Addr = *pAddr;
	CNetBase::SendPacket(nullptr, &Addr, &Packet, SecurityToken, Sixup != 0);
}

void cpp_net_send_control_msg(const NETADDR *pAddr, int Ack, int Ctrl, const unsigned char *pExtra, int ExtraSize, int SecurityToken, int Sixup)
{
	NETADDR Addr = *pAddr;
	CNetBase::SendControlMsg(nullptr, &Addr, Ack, Ctrl, ExtraSize ? pExtra : nullptr, ExtraSize, SecurityToken, Sixup != 0);
}

void cpp_net_send_control_msg_token7(const NETADDR *pAddr, unsigned Token, int Ack, int Ctrl, unsigned MyToken, int Extended)
{
	NETADDR Addr = *pAddr;
	CNetBase::SendControlMsgWithToken7(nullptr, &Addr, Token, Ack, Ctrl, MyToken, Extended != 0);
}

void cpp_net_send_connless(const NETADDR *pAddr, const unsigned char *pData, int Size, int Extended, unsigned char *pExtra)
{
	NETADDR Addr = *pAddr;
	CNetBase::SendPacketConnless(nullptr, &Addr, pData, Size, Extended != 0, pExtra);
}

void cpp_net_send_connless_token7(const NETADDR *pAddr, const unsigned char *pData, int Size, int Token, int ResponseToken)
{
	NETADDR Addr = *pAddr;
	CNetBase::SendPacketConnlessWithToken7(nullptr, &Addr, pData, Size, Token, ResponseToken);
}

// ---- stun.cpp ----

int cpp_net_stun_parse(const unsigned char *pMsg, int Size, const unsigned char *pSecret, int *pSuccess, NETADDR *pAddr)
{
	CStunData Data;
	mem_copy(Data.m_aSecret, pSecret, sizeof(Data.m_aSecret));
	bool Success;
	bool r = StunMessageParse(pMsg, Size, &Data, &Success, pAddr);
	*pSuccess = Success;
	return r;
}

// ---- ring buffer (resend buffer) ----

struct CRb
{
	CStaticRingBuffer<CNetChunkResend, NET_CONN_BUFFERSIZE> m_Buf;
};

void *cpp_net_rb_new() { return new CRb; }
void cpp_net_rb_free(void *p) { delete(CRb *)p; }
// returns the byte offset of the item in the arena or -1
int cpp_net_rb_alloc(void *p, int Size, int Tag)
{
	CRb *pRb = (CRb *)p;
	CNetChunkResend *pItem = pRb->m_Buf.Allocate(sizeof(CNetChunkResend) + Size);
	if(!pItem)
		return -1;
	pItem->m_Sequence = Tag;
	return 0;
}
int cpp_net_rb_pop(void *p) { return ((CRb *)p)->m_Buf.PopFirst(); }
// writes the tags of all items in order, returns the count
int cpp_net_rb_tags(void *p, int *pOut)
{
	CRb *pRb = (CRb *)p;
	int n = 0;
	for(CNetChunkResend *pR = pRb->m_Buf.First(); pR; pR = pRb->m_Buf.Next(pR))
		pOut[n++] = pR->m_Sequence;
	return n;
}

// ---- CNetClient ----

void *cpp_net_client_new() { return new CNetClient; }
void cpp_net_client_free(void *p)
{
	CNetClient *pC = (CNetClient *)p;
	pC->Close();
	delete pC;
}
int cpp_net_client_open(void *p, const NETADDR *pBind) { return ((CNetClient *)p)->Open(*pBind); }
void cpp_net_client_connect(void *p, const NETADDR *pAddrs, int Num) { ((CNetClient *)p)->Connect(pAddrs, Num); }
void cpp_net_client_connect7(void *p, const NETADDR *pAddrs, int Num) { ((CNetClient *)p)->Connect7(pAddrs, Num); }
void cpp_net_client_disconnect(void *p, const char *pReason) { ((CNetClient *)p)->Disconnect(pReason); }
void cpp_net_client_update(void *p) { ((CNetClient *)p)->Update(); }
int cpp_net_client_flush(void *p) { return ((CNetClient *)p)->Flush(); }
int cpp_net_client_state(void *p) { return ((CNetClient *)p)->State(); }
int cpp_net_client_conn_state(void *p) { return (int)((CNetClient *)p)->m_Connection.State(); }
void cpp_net_client_error(void *p, char *pOut, int Size) { str_copy(pOut, ((CNetClient *)p)->ErrorString(), Size); }
// [0]=seq [1]=ack [2]=peer ack [3]=security token [4]=token [5]=sixup [6]=resend buffer items
void cpp_net_client_conn_info(void *p, int *pOut)
{
	CNetConnection &C = ((CNetClient *)p)->m_Connection;
	pOut[0] = C.m_Sequence;
	pOut[1] = C.m_Ack;
	pOut[2] = C.m_PeerAck;
	pOut[3] = C.m_SecurityToken;
	pOut[4] = C.m_Token;
	pOut[5] = C.m_Sixup;
	int n = 0;
	for(CNetChunkResend *pR = C.m_Buffer.First(); pR; pR = C.m_Buffer.Next(pR))
		n++;
	pOut[6] = n;
}
int cpp_net_client_got_problems(void *p, int64_t MaxLatency) { return ((CNetClient *)p)->GotProblems(MaxLatency); }
void cpp_net_client_send(void *p, int Flags, const unsigned char *pData, int Size, const NETADDR *pAddr, const unsigned char *pExtra)
{
	CNetChunk Chunk;
	mem_zero(&Chunk, sizeof(Chunk));
	Chunk.m_ClientId = (Flags & NETSENDFLAG_CONNLESS) ? -1 : 0;
	Chunk.m_Address = *pAddr;
	Chunk.m_Flags = Flags;
	Chunk.m_DataSize = Size;
	Chunk.m_pData = pData;
	mem_copy(Chunk.m_aExtraData, pExtra, 4);
	((CNetClient *)p)->Send(&Chunk);
}
// pInfo: [0]=client id [1]=flags [2]=size [3]=response token; pAddr, pData, pExtra
int cpp_net_client_recv(void *p, int Sixup, int *pInfo, NETADDR *pAddr, unsigned char *pData, unsigned char *pExtra)
{
	CNetChunk Chunk;
	mem_zero(&Chunk, sizeof(Chunk));
	SECURITY_TOKEN Resp = 0x7E7E7E;
	int r = ((CNetClient *)p)->Recv(&Chunk, &Resp, Sixup != 0);
	pInfo[3] = Resp;
	if(!r)
		return 0;
	pInfo[0] = Chunk.m_ClientId;
	pInfo[1] = Chunk.m_Flags;
	pInfo[2] = Chunk.m_DataSize;
	*pAddr = Chunk.m_Address;
	mem_copy(pData, Chunk.m_pData, Chunk.m_DataSize);
	mem_copy(pExtra, Chunk.m_aExtraData, 4);
	return 1;
}
void cpp_net_client_feed_stun(void *p, const NETADDR *pAddr) { ((CNetClient *)p)->FeedStunServer(*pAddr); }
int cpp_net_client_connectivity(void *p, int NetType, NETADDR *pOut) { return (int)((CNetClient *)p)->GetConnectivity(NetType, pOut); }
}
