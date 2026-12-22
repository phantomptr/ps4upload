/* Copyright (C) 2026 John Törnblom

This program is free software; you can redistribute it and/or modify it
under the terms of the GNU General Public License as published by the
Free Software Foundation; either version 3, or (at your option) any
later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with this program; see the file COPYING. If not, see
<http://www.gnu.org/licenses/>.  */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/**
 * Read a payload from given path.
 **/
static int
path_read(const char *path, uint8_t **content, size_t *content_size) {
  uint8_t *buf;
  ssize_t size;
  FILE *f;

  if(!(f = fopen(path, "rb"))) {
    return -1;
  }
  if(fseek(f, 0, SEEK_END)) {
    return -1;
  }
  if((size = ftell(f)) < 0) {
    return -1;
  }
  if(fseek(f, 0, SEEK_SET)) {
    return -1;
  }
  if(!(buf = malloc(size))) {
    return -1;
  }
  if(fread(buf, 1, size, f) != size) {
    free(buf);
    return -1;
  }
  if(fclose(f)) {
    free(buf);
    return -1;
  }

  *content = buf;
  *content_size = size;

  return 0;
}

static int
hexval(char c) {
  if(c >= '0' && c <= '9') {
    return c - '0';
  }
  if(c >= 'a' && c <= 'f') {
    return c - 'a' + 10;
  }
  if(c >= 'A' && c <= 'F') {
    return c - 'A' + 10;
  }
  return -1;
}

static char *
uri_decode(const char *src, size_t len) {
  char *out;
  char *dst;
  int lo;
  int hi;

  if(!(out = malloc(len + 1))) {
    return 0;
  }

  dst = out;
  for(size_t i = 0; i < len; i++) {
    if(src[i] == '%' && i + 2 < len) {
      hi = hexval(src[i + 1]);
      lo = hexval(src[i + 2]);
      if(hi >= 0 && lo >= 0) {
        *dst++ = (char)((hi << 4) | lo);
        i += 2;
      } else {
        *dst++ = src[i];
      }
    } else {
      *dst++ = src[i];
    }
  }

  *dst = 0;

  return out;
}

static char *
uri_get_path(const char *uri) {
  size_t len = strlen(uri);
  const char *begin = 0;
  const char *end = 0;

  end = uri + len;
  for(int i = 0; i < len; i++) {
    if(!begin && uri[i] == ':' && uri[i + 1] == '/') {
      begin = uri + i + 1;
    } else if(uri[i] == '?' || uri[i] == '#' || uri[i] == '\0') {
      end = uri + i;
      break;
    }
  }

  return uri_decode(begin, end - begin);
}

char *
uri_get_filename(const char *uri) {
  const char *begin = 0;
  const char *end = 0;
  size_t len;

  if(!(len=strlen(uri))) {
    return 0;
  }

  end = uri + len;

  for(int i = 0; i < len; i++) {
    if(uri[i] == '/') {
      begin = uri + i + 1;
    } else if(uri[i] == '?' || uri[i] == '#' || uri[i] == '\0') {
      end = uri + i;
      break;
    }
  }

  return uri_decode(begin, end - begin);
}

int
uri_get_content(const char *uri, uint8_t **content, size_t *content_size) {
  int err = -1;
  char *path;

  if(!strncmp(uri, "file:/", 6)) {
    if((path = uri_get_path(uri))) {
      err = path_read(path, content, content_size);
      free(path);
    }
  }

  return err;
}

char *
uri_get_param(const char *uri, const char *name) {
  const char *begin;
  const char *end;
  const char *p;
  size_t len;

  if(!(p = strchr(uri, '?'))) {
    return 0;
  }

  p++;
  len = strlen(name);

  while(*p && *p != '#') {
    if(!strncmp(p, name, len) && p[len] == '=') {
      begin = p + len + 1;

      if(!(end = strchr(begin, '&'))) {
        if(!(end = strchr(begin, '#'))) {
          end = begin + strlen(begin);
        }
      }

      return uri_decode(begin, end - begin);
    }

    while(*p && *p != '&' && *p != '#') {
      p++;
    }

    if(*p == '&') {
      p++;
    }
  }

  return 0;
}
