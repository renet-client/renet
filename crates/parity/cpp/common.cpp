// Stubs shared by every module's shim. Add only symbols that no compiled
// upstream file defines.
#include <base/dbg.h>

#include <cstdio>
#include <cstdlib>

void dbg_assert_imp(const char *pFilename, int Line, const char *pFmt, ...)
{
	fprintf(stderr, "dbg_assert %s:%d %s\n", pFilename, Line, pFmt);
	abort();
}
