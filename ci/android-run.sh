#!/system/bin/sh
set -eu

directory=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
abi=$(cat "$directory/ABI")
supported=$(/system/bin/getprop ro.product.cpu.abilist)
if [ -z "$supported" ]; then
    supported=$(/system/bin/getprop ro.product.cpu.abi)
fi
case ",$supported," in
    *",$abi,"*) ;;
    *) printf 'This Light package requires %s. Device reports %s.\n' "$abi" "$supported" >&2; exit 1 ;;
esac

if [ ! -x "$directory/light" ]; then
    chmod u+x "$directory/light"
fi
exec "$directory/light" "$@"
