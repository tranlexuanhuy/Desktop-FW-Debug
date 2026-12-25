#!/bin/zsh
# Double-click to start FW Deck. Uses the first Python that has pyserial.
cd "$(dirname "$0")"
for py in python3 "$HOME/.platformio/penv/bin/python3"; do
  if "$py" -c "import serial" 2>/dev/null; then
    exec "$py" server.py "$@"
  fi
done
echo "Thiếu pyserial. Chạy: python3 -m pip install pyserial"
exit 1
