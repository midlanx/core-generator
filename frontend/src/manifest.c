#include "manifest.h"

#include <ctype.h>
#include <fnmatch.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "util.h"

static void push(strvec_t *v, const char *s)
{
	char *d = xstrdup(s);
	vec_push(&v->v, &v->n, &v->cap, sizeof *v->v, &d);
}

[[gnu::format(printf, 3, 4)]] static bool fail(char *err, size_t n, const char *fmt, ...)
{
	va_list ap;
	va_start(ap, fmt);
	(void)vsnprintf(err, n, fmt, ap);
	va_end(ap);
	return false;
}

/* Un argumento del sondeo: decimal (sin ceros a la izquierda) o hexadecimal con 0x, que entre en 64 bits. */
static bool probe_arg(const char *s, unsigned long long *v)
{
	bool hex = s[0] == '0' && (s[1] == 'x' || s[1] == 'X');
	const char *d = hex ? s + 2 : s;
	if (!*d || (!hex && d[0] == '0' && d[1]))
		return false;
	unsigned long long r = 0;
	for (; *d; d++) {
		unsigned k;
		if (isdigit((unsigned char)*d))
			k = (unsigned)(*d - '0');
		else if (hex && isxdigit((unsigned char)*d))
			k = (unsigned)(tolower((unsigned char)*d) - 'a' + 10);
		else
			return false;
		unsigned base = hex ? 16 : 10;
		if (r > (~0ULL - k) / base)
			return false;
		r = r * base + k;
	}
	*v = r;
	return true;
}

/* `syscall NOMBRE` o `syscall NOMBRE sondeo A0 A1 …` (p ya sin la clave). */
static bool syscall_line(manifest_t *m, char *p, const char *path, unsigned lineno, char *err, size_t n)
{
	manifest_probe_t pr = { .n = -1 };
	char *save = nullptr;
	char *name = strtok_r(p, " \t", &save);
	char *kw = strtok_r(nullptr, " \t", &save);
	if (kw) {
		if (strcmp(kw, "sondeo") != 0)
			return fail(err, n, "%s:%u: `syscall %s` sigue con `%s`: lo único que puede seguir es `sondeo`",
			            path, lineno, name, kw);
		if (strpbrk(name, "*?["))
			return fail(err, n, "%s:%u: `syscall %s` es un patrón: el sondeo va en una línea con el nombre",
			            path, lineno, name);
		pr.n = 0;
		for (char *a; (a = strtok_r(nullptr, " \t", &save));) {
			if (pr.n == MANIFEST_PROBE_MAX)
				return fail(err, n, "%s:%u: el sondeo de `%s` tiene más de %d argumentos", path, lineno,
				            name, MANIFEST_PROBE_MAX);
			if (!probe_arg(a, &pr.arg[pr.n]))
				return fail(err, n,
				            "%s:%u: el argumento `%s` del sondeo de `%s` no es un entero decimal ni 0x "
				            "hexadecimal",
				            path, lineno, a, name);
			pr.n++;
		}
		const manifest_probe_t *prev = manifest_probe(m, name);
		if (prev)
			return fail(err, n, "%s:%u: el sondeo de `%s` ya está en otra línea", path, lineno, name);
	}
	size_t cap = m->probe_cap, nn = m->syscall.n;
	vec_push(&m->probe, &nn, &cap, sizeof *m->probe, &pr);
	m->probe_cap = cap;
	push(&m->syscall, name);
	return true;
}

bool manifest_line(manifest_t *m, char *line, const char *path, unsigned lineno, char *err, size_t n)
{
	char *hash = strchr(line, '#');
	if (hash)
		*hash = '\0';
	char *p = line;
	while (isspace((unsigned char)*p))
		p++;
	char *end = p + strlen(p);
	while (end > p && isspace((unsigned char)end[-1]))
		*--end = '\0';
	if (!*p)
		return true;
	char *key = p;
	while (*p && !isspace((unsigned char)*p))
		p++;
	if (*p)
		*p++ = '\0';
	while (isspace((unsigned char)*p))
		p++;
	if (!*p)
		return fail(err, n, "%s:%u: `%s` sin valor", path, lineno, key);
	if (strcmp(key, "syscall") == 0)
		return syscall_line(m, p, path, lineno, err, n);
	if (strpbrk(p, " \t"))
		return fail(err, n, "%s:%u: `%s` toma un solo valor, hay espacios en `%s`", path, lineno, key, p);
	if (strcmp(key, "src") == 0)
		push(&m->src, p);
	else if (strcmp(key, "tu") == 0)
		push(&m->tu, p);
	else if (strcmp(key, "header") == 0)
		push(&m->header, p);
	else if (strcmp(key, "exclude") == 0)
		push(&m->exclude, p);
	else if (strcmp(key, "vk_header") == 0)
		push(&m->vk_header, p);
	else if (strcmp(key, "vk_struct") == 0)
		push(&m->vk_struct, p);
	else if (strcmp(key, "vk_typedef") == 0)
		push(&m->vk_typedef, p);
	else if (strcmp(key, "vk_const") == 0)
		push(&m->vk_const, p);
	else if (strcmp(key, "vk_pfn") == 0)
		push(&m->vk_pfn, p);
	else if (strcmp(key, "vk_global_fn") == 0)
		push(&m->vk_global_fn, p);
	else if (strcmp(key, "vk_instance_fn") == 0)
		push(&m->vk_instance_fn, p);
	else if (strcmp(key, "vk_device_fn") == 0)
		push(&m->vk_device_fn, p);
	else
		return fail(err, n, "%s:%u: directiva desconocida `%s`", path, lineno, key);
	return true;
}

bool manifest_parse(manifest_t *m, FILE *f, const char *path, char *err, size_t n)
{
	*m = (manifest_t){};
	char line[1024];
	unsigned lineno = 0;
	while (fgets(line, sizeof line, f)) {
		lineno++;
		if (!strchr(line, '\n') && !feof(f))
			return fail(err, n, "%s:%u: línea demasiado larga", path, lineno);
		if (!manifest_line(m, line, path, lineno, err, n))
			return false;
	}
	if (m->vk_header.n == 0 && (m->src.n == 0 || m->syscall.n == 0))
		return fail(err, n, "%s: el manifiesto no pide ninguna `src` o ninguna `syscall`", path);
	return true;
}

void manifest_load(manifest_t *m, const char *path)
{
	FILE *f = fopen(path, "r");
	if (!f)
		die("no se puede abrir el manifiesto %s", path);
	char err[1536];
	bool ok = manifest_parse(m, f, path, err, sizeof err);
	(void)fclose(f);
	if (!ok)
		dief("%s", err);
}

const manifest_probe_t *manifest_probe(const manifest_t *m, const char *name)
{
	for (size_t i = 0; i < m->syscall.n; i++)
		if (m->probe[i].n >= 0 && strcmp(m->syscall.v[i], name) == 0)
			return &m->probe[i];
	return nullptr;
}

bool manifest_excluded(const manifest_t *m, const char *name)
{
	for (size_t i = 0; i < m->exclude.n; i++)
		if (fnmatch(m->exclude.v[i], name, 0) == 0)
			return true;
	return false;
}

int manifest_header_index(const manifest_t *m, const char *rel)
{
	for (size_t i = 0; i < m->header.n; i++)
		if (strcmp(m->header.v[i], rel) == 0)
			return (int)i;
	return -1;
}

void manifest_free(manifest_t *m)
{
	strvec_t *all[] = {
		&m->src,          &m->syscall,        &m->tu,           &m->header,   &m->exclude,
		&m->vk_header,    &m->vk_struct,      &m->vk_typedef,   &m->vk_const, &m->vk_pfn,
		&m->vk_global_fn, &m->vk_instance_fn, &m->vk_device_fn,
	};
	for (size_t k = 0; k < sizeof all / sizeof *all; k++) {
		for (size_t i = 0; i < all[k]->n; i++)
			free(all[k]->v[i]);
		free(all[k]->v);
	}
	free(m->probe);
	*m = (manifest_t){};
}
