/* job.run op ARCHIVE_EXTRACT (12): unpack a .zip already on the PS4 into a folder there, as a job
 * with progress and cancel (zip_extract.c; the PS4 counterpart of PS5Upload's extractor, for zip
 * only: stored and deflate, zip64 sizes).
 *
 *   args {"path":"/data/a.zip","dest":"/data/a","overwrite"?:"1"}
 *
 * Before anything is written every entry is checked: a name that is absolute, holds "..", ".",
 * '\' or ':' (a path out of the folder), an encrypted entry or another method refuses the whole
 * archive; so does a file already there (unless overwrite) and a drive without room for all of
 * it plus its margin. The folder must be one delete and rename may change (writable roots, not
 * the helper's own folder, not save data). Folders are made below it, never through a link. Each
 * file is written to a temporary name beside it (.zip-<16 hex digits>.ava-part: short, so a name
 * of any allowed length has one, and checked to fit before anything is written), its CRC-32
 * checked, then renamed into place; a failed or stopped file leaves no part behind (the files
 * finished before it stay). A helper stopped in the middle leaves that one .ava-part file, which
 * the app's clean-up lists with the unfinished uploads. */
#ifndef PS4UPLOAD_ZIP_EXTRACT_H
#define PS4UPLOAD_ZIP_EXTRACT_H

void zip_extract_register(void);
/* 1 while an extract runs. Never waits. */
int zip_extract_busy(void);

#endif
