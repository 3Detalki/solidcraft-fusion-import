#!/bin/sh
# Batch import for the Inventor Import plugin of SolidCraft (Linux and macOS).
#
#   batch-import.sh FOLDER...        every .ipt in the folders and their subfolders
#   batch-import.sh PART.ipt...      these parts
#
# Each NAME.ipt becomes NAME.sc beside it: what File > Open gives. When that is the exact solid
# and not the feature history, NAME (history).sc is written too: the rebuilt history, which does
# not match the part. A part that already has its NAME.sc is skipped; nothing is overwritten.
# import-summary.html and import-reports/ go into the first folder given.
#
# Needs SolidCraft with the Inventor Import plugin installed (Preferences > Plugins).
#   SOLIDCRAFT_CLI          solidcraft-cli, when it is not on the PATH
#   BATCH_IMPORT_TIMEOUT    seconds one import may take (default 600; needs `timeout`)
set -u

cli=${SOLIDCRAFT_CLI:-solidcraft-cli}
limit=${BATCH_IMPORT_TIMEOUT:-600}

if [ $# -eq 0 ]; then
    echo "usage: batch-import.sh FOLDER_OR_PART..." >&2
    echo "Imports every Inventor part (.ipt) into a SolidCraft design (.sc) beside it." >&2
    exit 2
fi
if ! command -v "$cli" >/dev/null 2>&1; then
    echo "solidcraft-cli was not found. Install SolidCraft, or set SOLIDCRAFT_CLI to its solidcraft-cli." >&2
    exit 2
fi
case "$cli" in
    /*) ;;
    */*) cli=$(cd "$(dirname "$cli")" && pwd)/$(basename "$cli") ;;
esac
within=
if command -v timeout >/dev/null 2>&1; then
    within="timeout $limit"
fi

tmp=$(mktemp -d) || exit 2
list=$tmp/list.txt
rows=$tmp/rows.html
: >"$list"
: >"$rows"

# Where the summary and the reports go: the first folder given, or the first part's folder.
if [ -d "$1" ]; then root=$1; else root=$(dirname "$1"); fi
root=$(cd "$root" 2>/dev/null && pwd) || { echo "not found: $1" >&2; rm -rf "$tmp"; exit 2; }
reports=$root/import-reports

for arg in "$@"; do
    if [ -d "$arg" ]; then
        folder=$(cd "$arg" && pwd)
        find "$folder" -type d -name OldVersions -prune -o -type f -iname '*.ipt' -print >>"$list"
    elif [ -f "$arg" ]; then
        case "$arg" in
            *.[iI][pP][tT]) echo "$(cd "$(dirname "$arg")" && pwd)/$(basename "$arg")" >>"$list" ;;
            *) echo "left out, not an .ipt file: $arg" >&2 ;;
        esac
    else
        echo "not found: $arg" >&2
    fi
done
LC_ALL=C sort -u "$list" >"$tmp/sorted.txt"
total=$(grep -c . "$tmp/sorted.txt")

n=0 history=0 exact=0 exact_history=0 unchecked=0 failed=0 skipped=0 done_=0 stopped=

json_text() { printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g'; }
html_text() { printf '%s' "$1" | sed 's/&/\&amp;/g; s/</\&lt;/g; s/>/\&gt;/g'; }
# The first "KEY": "text" line of the reply, as plain text.
field() { sed -n 's/^ *"'"$1"'": "\(.*\)",\{0,1\}$/\1/p' "$tmp/out.json" | sed -n '1{s/\\"/"/g; s/\\\\/\\/g; p;}'; }
row() { # class, part, result, files, what the plugin says
    printf '<tr class="%s"><td>%s</td><td>%s</td><td>%s</td><td>%s</td></tr>\n' \
        "$1" "$(html_text "$2")" "$(html_text "$3")" "$(html_text "$4")" "$(html_text "$5")" >>"$rows"
}
# Imports $2 in folder $1 and saves it as $3; $4 is "" or the options of the import.
import() {
    printf '[{"command":"file.import","params":{"path":"%s"%s}},{"command":"file.save","params":{"path":"%s"}}]\n' \
        "$(json_text "$2")" "$4" "$(json_text "$3")" >"$tmp/job.json"
    rm -f "$tmp/out.json"
    # --keep-plugin-approvals: the approval given at Install (input_folder, to read the
    # mapping file beside the part); without it the plugin runs with nothing approved
    (cd "$1" && $within "$cli" --keep-plugin-approvals run "$tmp/job.json" --allow-errors --results --json-out "$tmp/out.json") \
        </dev/null >/dev/null 2>"$tmp/err.txt"
    code=$?
    [ -f "$tmp/out.json" ] && [ -f "$1/$3" ]
}
why() { # why the last import failed, in one line
    if [ "$code" -eq 124 ] && [ -n "$within" ]; then
        echo "stopped after $limit seconds"
        return
    fi
    text=$(sed -n '1{s/^error: //; s/^step [0-9]* ([a-z_.]*): //; p;}' "$tmp/err.txt")
    echo "${text:-solidcraft-cli stopped with code $code}"
}
counts() {
    echo "$done_ of $total parts: $history with history, $exact as exact solid ($exact_history with a history file), $unchecked with history not checked, $failed failed, $skipped skipped"
}
finish() {
    trap - EXIT INT TERM
    if [ "$total" -gt 0 ]; then
        {
            echo '<!doctype html><html><head><meta charset="utf-8"><link rel="icon" type="image/svg+xml" href="data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCA1MTIgNTEyIiB3aWR0aD0iNTEyIiBoZWlnaHQ9IjUxMiI+PHRpdGxlPkludmVudG9yIEltcG9ydCBmb3IgU29saWRDcmFmdDwvdGl0bGU+PGRlZnM+PGxpbmVhckdyYWRpZW50IGlkPSJnNGY5NWZmMmY2ZmU2IiB4MT0iMCIgeTE9IjAiIHgyPSIxIiB5Mj0iMSI+PHN0b3Agb2Zmc2V0PSIwIiBzdG9wLWNvbG9yPSIjNGY5NWZmIi8+PHN0b3Agb2Zmc2V0PSIxIiBzdG9wLWNvbG9yPSIjMmY2ZmU2Ii8+PC9saW5lYXJHcmFkaWVudD48bGluZWFyR3JhZGllbnQgaWQ9ImcxYzRjYWUxNDNhOGEiIHgxPSIwIiB5MT0iMCIgeDI9IjAiIHkyPSIxIj48c3RvcCBvZmZzZXQ9IjAiIHN0b3AtY29sb3I9IiMxYzRjYWUiLz48c3RvcCBvZmZzZXQ9IjEiIHN0b3AtY29sb3I9IiMxNDNhOGEiLz48L2xpbmVhckdyYWRpZW50PjxsaW5lYXJHcmFkaWVudCBpZD0iZzJhNjZkODFkNGZiNCIgeDE9IjAiIHkxPSIwIiB4Mj0iMCIgeTI9IjEiPjxzdG9wIG9mZnNldD0iMCIgc3RvcC1jb2xvcj0iIzJhNjZkOCIvPjxzdG9wIG9mZnNldD0iMSIgc3RvcC1jb2xvcj0iIzFkNGZiNCIvPjwvbGluZWFyR3JhZGllbnQ+PC9kZWZzPjxwYXRoIGQ9Ik0yNTkuNSwzMDYuNSBMMTk2LjYsMjcwLjEgTDEzMy42LDMwNi41IEwxOTYuNiwzNDIuOFoiIGZpbGw9InVybCgjZzRmOTVmZjJmNmZlNikiIGZpbGwtcnVsZT0iZXZlbm9kZCIgc3Ryb2tlPSIjMGIxZjRhIiBzdHJva2Utd2lkdGg9IjUuNyIgc3Ryb2tlLWxpbmVqb2luPSJyb3VuZCIgLz48cGF0aCBkPSJNMzc4LjQsMzc1LjEgTDMxNS40LDMzOC44IEwyNTIuNSwzNzUuMSBMMzE1LjQsNDExLjRaIiBmaWxsPSJ1cmwoI2c0Zjk1ZmYyZjZmZTYpIiBmaWxsLXJ1bGU9ImV2ZW5vZGQiIHN0cm9rZT0iIzBiMWY0YSIgc3Ryb2tlLXdpZHRoPSI1LjciIHN0cm9rZS1saW5lam9pbj0icm91bmQiIC8+PHBhdGggZD0iTTM3OC40LDQzNS43IEwzNzguNCwzNzUuMSBMMzE1LjQsNDExLjQgTDMxNS40LDQ3Mi4wWiIgZmlsbD0idXJsKCNnMWM0Y2FlMTQzYThhKSIgZmlsbC1ydWxlPSJldmVub2RkIiBzdHJva2U9IiMwYjFmNGEiIHN0cm9rZS13aWR0aD0iNS43IiBzdHJva2UtbGluZWpvaW49InJvdW5kIiAvPjxwYXRoIGQ9Ik0zMTUuNCwzMzguOCBMMzE1LjQsMTY5LjIgTDI1Mi41LDIwNS41IEwyNTIuNSwzNzUuMVoiIGZpbGw9InVybCgjZzFjNGNhZTE0M2E4YSkiIGZpbGwtcnVsZT0iZXZlbm9kZCIgc3Ryb2tlPSIjMGIxZjRhIiBzdHJva2Utd2lkdGg9IjUuNyIgc3Ryb2tlLWxpbmVqb2luPSJyb3VuZCIgLz48cGF0aCBkPSJNMzc4LjQsMTQ1LjAgTDE5Ni42LDQwLjAgTDEzMy42LDc2LjMgTDMxNS40LDE4MS4zWiIgZmlsbD0idXJsKCNnNGY5NWZmMmY2ZmU2KSIgZmlsbC1ydWxlPSJldmVub2RkIiBzdHJva2U9IiMwYjFmNGEiIHN0cm9rZS13aWR0aD0iNS43IiBzdHJva2UtbGluZWpvaW49InJvdW5kIiAvPjxwYXRoIGQ9Ik0zNzguNCwyMDUuNSBMMzc4LjQsMTQ1LjAgTDMxNS40LDE4MS4zIEwzMTUuNCwyNDEuOVoiIGZpbGw9InVybCgjZzFjNGNhZTE0M2E4YSkiIGZpbGwtcnVsZT0iZXZlbm9kZCIgc3Ryb2tlPSIjMGIxZjRhIiBzdHJva2Utd2lkdGg9IjUuNyIgc3Ryb2tlLWxpbmVqb2luPSJyb3VuZCIgLz48cGF0aCBkPSJNMTMzLjYsMzY3LjAgTDMxNS40LDQ3Mi4wIEwzMTUuNCw0MTEuNCBMMjUyLjUsMzc1LjEgTDI1Mi41LDIwNS41IEwzMTUuNCwyNDEuOSBMMzE1LjQsMTgxLjMgTDEzMy42LDc2LjMgTDEzMy42LDEzNi45IEwxOTYuNiwxNzMuMiBMMTk2LjYsMzQyLjggTDEzMy42LDMwNi41WiIgZmlsbD0idXJsKCNnMmE2NmQ4MWQ0ZmI0KSIgZmlsbC1ydWxlPSJldmVub2RkIiBzdHJva2U9IiMwYjFmNGEiIHN0cm9rZS13aWR0aD0iNS43IiBzdHJva2UtbGluZWpvaW49InJvdW5kIiAvPjwvc3ZnPg=="><title>Inventor batch import</title><style>'
            echo 'body{font:14px sans-serif;margin:2em}table{border-collapse:collapse}td,th{border:1px solid #bbb;padding:4px 8px;text-align:left;vertical-align:top}'
            echo '.exact td{background:#fff6dd}.failed td{background:#ffe1e1}.skipped td{color:#777}</style></head><body>'
            echo '<h1>Inventor batch import</h1>'
            printf '<p>%s</p>\n' "$(html_text "$(counts)")"
            [ -n "$stopped" ] && printf '<p><b>%s</b></p>\n' "$(html_text "$stopped")"
            echo '<p>History: the design holds the features and equals the solid stored in the part. Exact solid: the design holds that solid as one body with the parameters and sketches; the file with (history) holds the rebuilt features, which do not give the same solid. History not checked: the stored solid could not be read, so the features were not compared with it. The full report of each part is in import-reports.</p>'
            echo '<table><tr><th>Part</th><th>Result</th><th>Files written</th><th>What the plugin says</th></tr>'
            cat "$rows"
            echo '</table></body></html>'
        } >"$root/import-summary.html"
        echo
        counts
        [ -n "$stopped" ] && echo "$stopped"
        echo "Summary: $root/import-summary.html"
    fi
    rm -rf "$tmp"
    if [ -n "$stopped" ]; then exit 2; fi
    [ "$failed" -eq 0 ]
    exit $?
}
trap 'stopped="Stopped before the end."; finish' INT TERM
trap finish EXIT

if [ "$total" -eq 0 ]; then
    echo "No .ipt files found." >&2
    failed=1
    exit 1
fi

while IFS= read -r part; do
    n=$((n + 1))
    dir=$(dirname "$part")
    file=$(basename "$part")
    name=${file%.*}
    case "$part" in
        "$root"/*) rel=${part#"$root"/} ;;
        *) rel=$file ;;
    esac
    report=$reports/${rel%.*}
    printf '[%s/%s] %s: ' "$n" "$total" "$rel"
    done_=$n

    if [ -e "$dir/$name.sc" ]; then
        skipped=$((skipped + 1))
        echo "skipped, $name.sc exists"
        earlier=
        if [ -f "$report.json" ]; then
            cp "$report.json" "$tmp/out.json"
            earlier=" Its import said: $(field summary)"
        fi
        row skipped "$rel" "skipped" "" "$name.sc exists already.$earlier"
        continue
    fi
    if ! import "$dir" "$file" "$name.sc" ""; then
        text=$(why)
        case "$text" in
            *"no installed, enabled importer plugin"*)
                echo "stopped"
                stopped="The Inventor Import plugin is not installed or is turned off. Install inventor-import.zip in SolidCraft under Preferences > Plugins > Install plugin, then run this again."
                done_=$((n - 1))
                exit 2
                ;;
        esac
        failed=$((failed + 1))
        echo "FAILED: $text"
        row failed "$rel" "failed" "" "$text"
        continue
    fi
    mkdir -p "$(dirname "$report")"
    cp "$tmp/out.json" "$report.json"
    design=$(field design)
    status=$(field status)
    summary=$(field summary)
    errors=$(sed -n 's/^ *"errors": \([0-9]*\),\{0,1\}$/\1/p' "$tmp/out.json" | sed -n 1p)
    if [ "${errors:-0}" -gt 0 ]; then
        summary="$summary ($errors feature(s) of the design have an error)"
    fi
    files=$name.sc
    class=ok
    case "$design" in
        "exact body")
            exact=$((exact + 1))
            class=exact
            result="exact solid"
            kept="$name (history).sc"
            if [ -e "$dir/$kept" ]; then
                summary="$summary [$kept exists already and was left as it is]"
            elif import "$dir" "$file" "$kept" ',"options":{"content":"history"}'; then
                if [ "$(field design)" = "feature history, kept on request" ]; then
                    cp "$tmp/out.json" "$report (history).json"
                    exact_history=$((exact_history + 1))
                    files="$files, $kept"
                    result="exact solid, and the history that does not match"
                else
                    rm -f "$dir/$kept"
                    summary="$summary [no history could be given for this part]"
                fi
            else
                summary="$summary [the history could not be saved: $(why)]"
            fi
            ;;
        "feature history"*)
            case "$status" in
                "no reference" | "not checked")
                    unchecked=$((unchecked + 1))
                    class=unchecked
                    result="history, not checked"
                    ;;
                *)
                    history=$((history + 1))
                    result="history"
                    ;;
            esac
            ;;
        *)
            history=$((history + 1))
            result="imported"
            ;;
    esac
    echo "$result"
    row "$class" "$rel" "$result" "$files" "$summary"
done <"$tmp/sorted.txt"
