#!/bin/sh
APP_DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$APP_DIR" || exit 1

export HOME="/mnt/SDCARD"
export LD_LIBRARY_PATH="$APP_DIR/lib:/usr/trimui/lib:/usr/lib:/lib:$LD_LIBRARY_PATH"
export SDL_VIDEODRIVER=mali
export SDL_AUDIODRIVER=alsa
export LIBASOUND_THREAD_SAFE=0
export SDL_NOMOUSE=1

# TrimUI Brick Pro SDL2 GameController Mapping (Physical A=b1/East, B=b0/South, X=b2/North, Y=b3/West)
export SDL_GAMECONTROLLERCONFIG="030000005e0400008e02000014010000,TRIMUI Player1,a:b0,b:b1,x:b3,y:b2,back:b8,start:b9,guide:b10,leftshoulder:b4,rightshoulder:b5,lefttrigger:b6,righttrigger:b7,dpleft:h0.8,dpright:h0.2,dpup:h0.1,dpdown:h0.4,leftx:a0,lefty:a1,platform:Linux,"

# Thermal & battery optimization: switch off leftover game 'performance' governor
HELPERS=/mnt/SDCARD/spruce/scripts/helperFunctions.sh
if [ -f "$HELPERS" ]; then
    . "$HELPERS"
    command -v set_smart >/dev/null 2>&1 && set_smart
else
    for g in /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor; do
        [ -w "$g" ] && echo schedutil > "$g" 2>/dev/null || echo ondemand > "$g" 2>/dev/null || true
    done
    for f in /sys/devices/system/cpu/cpu*/cpufreq/scaling_max_freq; do
        [ -w "$f" ] && echo 1200000 > "$f" 2>/dev/null || true
    done
fi

# Prevent StockOS keymon from sleeping/killing audio while Screen Off or idle
echo 1 > /tmp/stay_awake 2>/dev/null
echo 1 > /tmp/stay_alive 2>/dev/null

# Pause TrimUI stock musicserver while Xinced owns ALSA / USB DAC (prevents idle spin & ALSA contention)
MUSICSERVER=$(pidof musicserver 2>/dev/null) && kill -STOP $MUSICSERVER 2>/dev/null

# Enable bottom USB-C OTG host mode so Conexant CX31993 & USB-C DACs enumerate on StockOS
USBC0=/sys/devices/platform/soc/usbc0
if [ -r "$USBC0/usb_host" ] && [ "$(cat "$USBC0/otg_role" 2>/dev/null)" != "usb_host" ]; then
    cat "$USBC0/usb_host" > /dev/null 2>&1
    sleep 0.6
fi

# Ensure executables have +x permission on SD card
chmod +x "$APP_DIR/xincedd" "$APP_DIR/xinced-ui" 2>/dev/null || true

# Reconnect cleanly if xincedd is already running in background (only restart if binary was updated)
XINCED_VER="0.2"
if pgrep -x "xincedd" > /dev/null 2>&1; then
    CUR_VER="$(cat /tmp/xincedd.ver 2>/dev/null || true)"
    if [ -n "$CUR_VER" ] && [ "$CUR_VER" != "$XINCED_VER" ]; then
        killall -9 xincedd 2>/dev/null || true
        rm -f /tmp/xinced.sock
        sleep 0.25
    elif [ -f /tmp/xincedd.stamp ] && [ "$APP_DIR/xincedd" -nt /tmp/xincedd.stamp ]; then
        killall -9 xincedd 2>/dev/null || true
        rm -f /tmp/xinced.sock
        sleep 0.25
    elif [ ! -S /tmp/xinced.sock ]; then
        killall -9 xincedd 2>/dev/null || true
        sleep 0.25
    else
        [ -f /tmp/xincedd.ver ] || echo "$XINCED_VER" > /tmp/xincedd.ver 2>/dev/null || true
        [ -f /tmp/xincedd.stamp ] || touch /tmp/xincedd.stamp 2>/dev/null || true
    fi
fi

# Start background audio daemon if not already running
if ! pgrep -x "xincedd" > /dev/null 2>&1; then
    rm -f /tmp/xinced.sock 2>/dev/null || true
    "$APP_DIR/xincedd" > "$APP_DIR/xincedd.log" 2>&1 &
    echo "$XINCED_VER" > /tmp/xincedd.ver 2>/dev/null || true
    touch /tmp/xincedd.stamp 2>/dev/null || true
    sleep 0.45
fi

# Launch SDL2 UI
"$APP_DIR/xinced-ui" > "$APP_DIR/xinced-ui.log" 2>&1

# Cleanup when exiting UI
rm -f /tmp/stay_awake /tmp/stay_alive 2>/dev/null

# If background audio daemon is NOT still running, restore stock musicserver & USB charging role
if ! pgrep -x "xincedd" > /dev/null 2>&1; then
    MUSICSERVER=$(pidof musicserver 2>/dev/null) && kill -CONT $MUSICSERVER 2>/dev/null
    if [ "$(cat "$USBC0/otg_role" 2>/dev/null)" = "usb_host" ]; then
        cat "$USBC0/usb_null" > /dev/null 2>&1
    fi
fi

sync
