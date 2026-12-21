// C ABI shims over the original C++ so Rust tests can call it.
#include <base/dbg.h>
#include <engine/shared/compression.h>
#include <engine/shared/huffman.h>
#include <engine/shared/packer.h>

#include <cstdio>
#include <cstdlib>
#include <cstring>


static CHuffman *Huff()
{
	static CHuffman *s_p = nullptr;
	if(!s_p)
	{
		s_p = new CHuffman;
		s_p->Init();
	}
	return s_p;
}

extern "C" {
int cpp_huffman_compress(const void *in, int in_size, void *out, int out_size) { return Huff()->Compress(in, in_size, out, out_size); }
int cpp_huffman_decompress(const void *in, int in_size, void *out, int out_size) { return Huff()->Decompress(in, in_size, out, out_size); }

int cpp_varint_pack(unsigned char *dst, int v, int dst_size)
{
	unsigned char *p = CVariableInt::Pack(dst, v, dst_size);
	return p ? (int)(p - dst) : -1;
}
int cpp_varint_unpack(const unsigned char *src, int src_size, int *out)
{
	const unsigned char *p = CVariableInt::Unpack(src, out, src_size);
	return p ? (int)(p - src) : -1;
}

// Packs: ints, then a string with limit/truncation. Returns size or -1 on error.
int cpp_pack_mixed(const int *ints, int n, const char *str, int limit, int allow_trunc, unsigned char *out)
{
	CPacker P;
	P.Reset();
	for(int i = 0; i < n; i++)
		P.AddInt(ints[i]);
	P.AddString(str, limit, allow_trunc != 0);
	if(P.Error())
		return -1;
	memcpy(out, P.Data(), P.Size());
	return P.Size();
}

// Unpacks one int then one string; writes the string (NUL-terminated) to out_str.
int cpp_unpack_int_string(const unsigned char *data, int size, int sanitize, int *out_int, char *out_str, int out_str_size)
{
	unsigned char aBuf[4096];
	memcpy(aBuf, data, size);
	CUnpacker U;
	U.Reset(aBuf, size);
	*out_int = U.GetInt();
	const char *s = U.GetString(sanitize);
	snprintf(out_str, out_str_size, "%s", s);
	return U.Error() ? 1 : 0;
}
}
