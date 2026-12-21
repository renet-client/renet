// C ABI over the original image code for the differential tests.
// Log messages are captured per thread so parallel tests stay separate.
#include <base/dbg.h>
#include <base/io.h>
#include <base/log.h>

#include <engine/gfx/image_loader.h>
#include <engine/gfx/image_manipulation.h>
#include <engine/image.h>

#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>

static thread_local std::string gs_Logs;

void dbg_assert_imp(const char *pFilename, int Line, const char *pFmt, ...)
{
	fprintf(stderr, "dbg_assert %s:%d %s\n", pFilename, Line, pFmt);
	abort();
}

void log_log_v(LEVEL Level, const char *pSys, const char *pFmt, va_list Args)
{
	char aBuf[4096];
	vsnprintf(aBuf, sizeof(aBuf), pFmt, Args);
	gs_Logs += std::to_string((int)Level);
	gs_Logs += '|';
	gs_Logs += pSys;
	gs_Logs += '|';
	gs_Logs += aBuf;
	gs_Logs += '\n';
}

void log_log(LEVEL Level, const char *pSys, const char *pFmt, ...)
{
	va_list Args;
	va_start(Args, pFmt);
	log_log_v(Level, pSys, pFmt, Args);
	va_end(Args);
}

void log_log_color(LEVEL Level, LOG_COLOR Color, const char *pSys, const char *pFmt, ...)
{
	va_list Args;
	va_start(Args, pFmt);
	log_log_v(Level, pSys, pFmt, Args);
	va_end(Args);
}

static void MakeImage(CImageInfo &Image, size_t w, size_t h, int Fmt, const uint8_t *pData)
{
	Image.m_Width = w;
	Image.m_Height = h;
	Image.m_Format = (CImageInfo::EImageFormat)Fmt;
	Image.Allocate();
	if(Image.DataSize())
		memcpy(Image.m_pData, pData, Image.DataSize());
}

static uint8_t *Dup(const uint8_t *pData, size_t Size)
{
	uint8_t *p = (uint8_t *)malloc(Size ? Size : 1);
	if(Size)
		memcpy(p, pData, Size);
	return p;
}

extern "C" {

// Returns the captured log lines ("level|sys|message\n" each) and clears them.
size_t cpp_image_take_logs(char *pOut, size_t Cap)
{
	size_t n = gs_Logs.size();
	if(pOut && Cap >= n)
	{
		memcpy(pOut, gs_Logs.data(), n);
		gs_Logs.clear();
	}
	return n;
}

void cpp_image_free(void *p) { free(p); }

size_t cpp_image_pixel_size(int Fmt) { return CImageInfo::PixelSize((CImageInfo::EImageFormat)Fmt); }
const char *cpp_image_format_name(int Fmt) { return CImageInfo::FormatName((CImageInfo::EImageFormat)Fmt); }

size_t cpp_image_data_size(size_t w, size_t h, int Fmt)
{
	CImageInfo Image;
	Image.m_Width = w;
	Image.m_Height = h;
	Image.m_Format = (CImageInfo::EImageFormat)Fmt;
	return Image.DataSize();
}

bool cpp_image_data_equals(size_t w1, size_t h1, int f1, const uint8_t *p1, size_t w2, size_t h2, int f2, const uint8_t *p2)
{
	CImageInfo A, B;
	A.m_Width = w1;
	A.m_Height = h1;
	A.m_Format = (CImageInfo::EImageFormat)f1;
	A.m_pData = (uint8_t *)p1;
	B.m_Width = w2;
	B.m_Height = h2;
	B.m_Format = (CImageInfo::EImageFormat)f2;
	B.m_pData = (uint8_t *)p2;
	bool r = A.DataEquals(B);
	A.m_pData = nullptr;
	B.m_pData = nullptr;
	return r;
}

void cpp_image_pixel_color(size_t w, size_t h, int Fmt, const uint8_t *pData, size_t x, size_t y, float *pOut)
{
	CImageInfo Image;
	MakeImage(Image, w, h, Fmt, pData);
	ColorRGBA c = Image.PixelColor(x, y);
	pOut[0] = c.r;
	pOut[1] = c.g;
	pOut[2] = c.b;
	pOut[3] = c.a;
}

void cpp_image_set_pixel_color(size_t w, size_t h, int Fmt, uint8_t *pData, size_t x, size_t y, const float *pColor)
{
	CImageInfo Image;
	MakeImage(Image, w, h, Fmt, pData);
	Image.SetPixelColor(x, y, ColorRGBA(pColor[0], pColor[1], pColor[2], pColor[3]));
	memcpy(pData, Image.m_pData, Image.DataSize());
}

void cpp_image_copy_rect_from(size_t dw, size_t dh, int dFmt, uint8_t *pDest, size_t sw, size_t sh, int sFmt, const uint8_t *pSrc,
	size_t SrcX, size_t SrcY, size_t Width, size_t Height, size_t DestX, size_t DestY)
{
	CImageInfo Dest, Src;
	MakeImage(Dest, dw, dh, dFmt, pDest);
	MakeImage(Src, sw, sh, sFmt, pSrc);
	Dest.CopyRectFrom(Src, SrcX, SrcY, Width, Height, DestX, DestY);
	memcpy(pDest, Dest.m_pData, Dest.DataSize());
}

bool cpp_image_convert_to_rgba(size_t w, size_t h, int Fmt, const uint8_t *pData, uint8_t *pDest)
{
	CImageInfo Image;
	MakeImage(Image, w, h, Fmt, pData);
	return ConvertToRgba(pDest, Image);
}

// ConvertToRgba(CImageInfo &): returns the new data (malloc'd, w*h*4 bytes)
uint8_t *cpp_image_convert_to_rgba_inplace(size_t w, size_t h, int Fmt, const uint8_t *pData, bool *pWasRgba, int *pNewFmt)
{
	CImageInfo Image;
	MakeImage(Image, w, h, Fmt, pData);
	*pWasRgba = ConvertToRgba(Image);
	*pNewFmt = Image.m_Format;
	return Dup(Image.m_pData, Image.DataSize());
}

void cpp_image_grayscale(size_t w, size_t h, int Fmt, uint8_t *pData)
{
	CImageInfo Image;
	MakeImage(Image, w, h, Fmt, pData);
	ConvertToGrayscale(Image);
	memcpy(pData, Image.m_pData, Image.DataSize());
}

void cpp_image_grayscale_rect(size_t w, size_t h, int Fmt, uint8_t *pData, size_t x, size_t y, size_t rw, size_t rh)
{
	CImageInfo Image;
	MakeImage(Image, w, h, Fmt, pData);
	ConvertToGrayscaleRect(Image, x, y, rw, rh);
	memcpy(pData, Image.m_pData, Image.DataSize());
}

void cpp_image_colorize(size_t w, size_t h, int Fmt, uint8_t *pData, float Hue, float Sat, size_t x, size_t y, size_t rw, size_t rh)
{
	CImageInfo Image;
	MakeImage(Image, w, h, Fmt, pData);
	ColorizeWithHueRect(Image, Hue, Sat, x, y, rw, rh);
	memcpy(pData, Image.m_pData, Image.DataSize());
}

void cpp_image_dilate(uint8_t *pData, int w, int h) { DilateImage(pData, w, h); }

void cpp_image_dilate_sub(uint8_t *pData, int w, int h, int x, int y, int sw, int sh) { DilateImageSub(pData, w, h, x, y, sw, sh); }

uint8_t *cpp_image_resize(const uint8_t *pData, int w, int h, int nw, int nh, int bpp) { return ResizeImage(pData, w, h, nw, nh, bpp); }

int cpp_image_highest_bit(int v) { return HighestBit(v); }

// LoadPng(CByteBufferReader &): on success the data is malloc'd.
bool cpp_image_load_png(const uint8_t *pPng, size_t Size, const char *pContext, size_t *pW, size_t *pH, int *pFmt, uint8_t **ppData, int *pIncompatible)
{
	CByteBufferReader Reader(pPng, Size);
	CImageInfo Image;
	int Incompatible = -1;
	bool r = CImageLoader::LoadPng(Reader, pContext, Image, Incompatible);
	*pIncompatible = Incompatible;
	if(!r)
		return false;
	*pW = Image.m_Width;
	*pH = Image.m_Height;
	*pFmt = Image.m_Format;
	*ppData = Dup(Image.m_pData, Image.DataSize());
	return true;
}

// LoadPng(IOHANDLE): the file variant (format restriction, file errors).
bool cpp_image_load_png_file(const char *pPath, size_t *pW, size_t *pH, int *pFmt, uint8_t **ppData, int *pIncompatible)
{
	CImageInfo Image;
	int Incompatible = -1;
	bool r = CImageLoader::LoadPng(io_open(pPath, IOFLAG_READ), pPath, Image, Incompatible);
	*pIncompatible = Incompatible;
	if(!r)
		return false;
	*pW = Image.m_Width;
	*pH = Image.m_Height;
	*pFmt = Image.m_Format;
	*ppData = Dup(Image.m_pData, Image.DataSize());
	return true;
}

bool cpp_image_save_png(size_t w, size_t h, int Fmt, const uint8_t *pData, uint8_t **ppOut, size_t *pSize)
{
	CImageInfo Image;
	MakeImage(Image, w, h, Fmt, pData);
	CByteBufferWriter Writer;
	bool r = CImageLoader::SavePng(Writer, Image);
	*ppOut = Dup(Writer.Data(), Writer.Size());
	*pSize = Writer.Size();
	return r;
}
}
