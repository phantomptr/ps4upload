/* cred_lock.h */
#include "cred_lock.h"

#include <pthread.h>

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;

void cred_lock(void) { pthread_mutex_lock(&g_mu); }
void cred_unlock(void) { pthread_mutex_unlock(&g_mu); }
