#!/usr/bin/env bash
# Проверки репозитория без сборки:
#   1. формулировки — в документации и исходниках нет запрещённых имён и терминов;
#   2. ссылки — относительные ссылки в документации ведут на существующие файлы;
#   3. объём — документы не выходят за пределы строк.
#
# Список запрещённых имён и терминов в репозитории не хранится. Он передаётся переменной окружения
# FORBIDDEN_TERMS: по одному регулярному выражению в строке, расширенный синтаксис grep; пустые строки
# и строки с решёткой пропускаются. В CI пустой список — ошибка.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

failed=0
readonly skipped='^(Cargo\.lock|proto/google/|proto/grpc/)'

# 1. Формулировки. Список ищется с учётом регистра: собственные имена всегда строчные
#    (redup-bootstrap, redup.bootstrap.v1) и под шаблоны не попадают.
pattern=${FORBIDDEN_TERMS:-}
if [[ -z "$pattern" ]]; then
	if [[ -n "${CI:-}" ]]; then
		echo 'формулировки: не задана переменная FORBIDDEN_TERMS' >&2
		failed=1
	else
		echo 'формулировки: переменная FORBIDDEN_TERMS не задана, проверка пропущена' >&2
	fi
else
	pattern=$(grep -vE '^[[:space:]]*(#|$)' <<<"$pattern" | paste -sd '|' -)
fi

check_wording() {
	local matches
	matches=$(grep -nIE -e "$pattern" -- "$1" || true)
	if [[ -n "$matches" ]]; then
		printf 'формулировки: %s\n%s\n' "$1" "$matches" >&2
		failed=1
	fi
}

check_links() {
	local file target base
	file="$1"
	base=$(dirname -- "$file")
	while IFS= read -r target; do
		[[ -z "$target" ]] && continue
		target=${target%%#*}
		if [[ ! -e "$base/$target" ]]; then
			printf 'ссылка: %s ведёт на несуществующее %s\n' "$file" "$target" >&2
			failed=1
		fi
	done < <(grep -oE '\]\([^)]+\)' -- "$file" | sed -E 's/^\]\(//; s/\)$//; s/[[:space:]]+"[^"]*"$//' | grep -vE '^(https?://|mailto:|#)' || true)
}

check_limit() {
	local lines
	if [[ -f "$2" ]]; then
		lines=$(wc -l <"$2")
		if ((lines > $3)); then
			printf 'объём: %s — %d строк, предел %d\n' "$2" "$lines" "$3" >&2
			failed=1
		fi
	fi
}

while IFS= read -r file; do
	[[ -f "$file" ]] || continue
	case "$file" in
	*.md) check_links "$file" ;;
	esac
	if [[ -n "$pattern" ]] && ! [[ "$file" =~ $skipped ]]; then
		check_wording "$file"
	fi
done < <(git ls-files --cached --others --exclude-standard | sort -u)

# 3. Объём. Пределы — из docs/conventions.md.
check_limit README.md 'README.md' 80
check_limit architecture 'docs/architecture.md' 300
check_limit conventions 'docs/conventions.md' 250
while IFS= read -r readme; do
	check_limit crate "$readme" 40
done < <(ls crates/*/README.md 2>/dev/null || true)

if ((failed)); then
	echo 'Проверка репозитория не пройдена.' >&2
	exit 1
fi
echo 'Проверка репозитория пройдена.'
