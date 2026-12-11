/* libsmb2 build configuration for ps4upload (written by hand, not generated): the PS4 (the PS4
 * Payload SDK's FreeBSD 9 libc) and host builds (macOS, Linux). See README.md. */
#ifndef PS4UPLOAD_LIBSMB2_CONFIG_H
#define PS4UPLOAD_LIBSMB2_CONFIG_H

#define HAVE_ARPA_INET_H 1
#define HAVE_FCNTL_H 1
#define HAVE_INTTYPES_H 1
#define HAVE_NETDB_H 1
#define HAVE_NETINET_IN_H 1
#define HAVE_NETINET_TCP_H 1
#define HAVE_POLL_H 1
#define HAVE_STDINT_H 1
#define HAVE_STDIO_H 1
#define HAVE_STDLIB_H 1
#define HAVE_STRINGS_H 1
#define HAVE_STRING_H 1
#define HAVE_SYS_IOCTL_H 1
#define HAVE_SYS_SOCKET_H 1
#define HAVE_SYS_STAT_H 1
#define HAVE_SYS_TYPES_H 1
#define HAVE_SYS_UIO_H 1
#define HAVE_TIME_H 1
#define HAVE_SYS_TIME_H 1
#define HAVE_UNISTD_H 1
#define HAVE_ERRNO_H 1
#define HAVE_SOCKADDR_STORAGE 1
#define HAVE_STRUCT_ADDRINFO 1
#define HAVE_STRUCT_IOVEC 1
#define HAVE_LINGER 1
#define STDC_HEADERS 1
#if defined(__FreeBSD__) || defined(__APPLE__)
#define HAVE_SOCKADDR_LEN 1
#define HAVE_SOCK_SIN_LEN 1
#endif
/* The NTLM client challenge and the SMB3 nonces. */
#if defined(__FreeBSD__) || defined(__APPLE__)
#define HAVE_ARC4RANDOM_BUF 1
#else
#define HAVE_DEV_URANDOM 1
#endif

#ifdef __ORBIS__
/* The PS4: calls its libc does not have, or that the helper must not import (a link-time import
 * the console lacks stops the whole helper from starting), go to the helper's own versions in
 * src/minion_smb.c. Renamed here, before any system header, so their declarations follow. */
#define arc4random_buf msmb_ps4_random_buf  /* kern.arandom; the SDK's libc has none */
#define getaddrinfo msmb_ps4_getaddrinfo    /* a numeric address, else Sony's resolver */
#define freeaddrinfo msmb_ps4_freeaddrinfo
#define getlogin_r msmb_ps4_getlogin_r      /* no login name: "Guest" until the share's user is set */
#define writev msmb_ps4_writev              /* send() in a loop: no new import */
#define readv msmb_ps4_readv                /* recv() into the first part: no new import */
/* Only the library's server half (never used here) calls these two: the SDK has no gethostname,
 * and select would be a new import. Both fail. */
#define gethostname msmb_ps4_gethostname
#define select msmb_ps4_select
/* TCP_NODELAY's level without getprotobyname("tcp") (no /etc/protocols on the PS4). */
#define SOL_TCP IPPROTO_TCP
#endif

/* aes128ccm.c marks scratch buffers with _U_; upstream leaves it to the build to define. */
#ifndef _U_
#define _U_ __attribute__((unused))
#endif

#define PACKAGE "libsmb2"
#define PACKAGE_NAME "libsmb2"
#define PACKAGE_VERSION "6.2-ps4upload"
#define VERSION "6.2-ps4upload"

#endif
