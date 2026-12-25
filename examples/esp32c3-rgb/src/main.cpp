// RGB LED test firmware for ESP32-C3 Super Mini, used to exercise FW Deck.
// Auto mode fades the LED up and down, one colour per cycle, so the simulated
// voltage and current keep changing.
// Short press BOOT: next mode. Serial: r g b w o (colour/off), a (auto), c (crash).
#include <Arduino.h>

// WS2812 data pin. Boards differ: change to 10 or 2 if the LED stays dark.
constexpr uint8_t RGB_PIN = 8;
constexpr uint8_t BUTTON_PIN = 9;  // BOOT button
constexpr uint8_t BRIGHTNESS = 40; // fixed colours, 0..255
constexpr uint8_t PEAK = 160;      // top of the fade, 0..255
constexpr uint32_t FADE_MS = 4000; // one fade up and down

enum Mode { AUTO, RED, GREEN, BLUE, WHITE, OFF, MODE_COUNT };
const char *const MODE_NAMES[] = {"auto", "red", "green", "blue", "white", "off"};

Mode mode = AUTO;
uint8_t red, green, blue;
uint32_t fadeStart = 0;

void setColor(uint8_t r, uint8_t g, uint8_t b) {
  red = r;
  green = g;
  blue = b;
  neopixelWrite(RGB_PIN, r, g, b);
}

// Red, green, blue, white in turn. Level rises for half a cycle, then falls.
void breathe() {
  uint32_t elapsed = millis() - fadeStart;
  uint32_t phase = elapsed % FADE_MS;
  uint32_t half = FADE_MS / 2;
  uint8_t level = (phase < half ? phase : FADE_MS - phase) * PEAK / half;
  switch ((elapsed / FADE_MS) % 4) {
    case 0: setColor(level, 0, 0); break;
    case 1: setColor(0, level, 0); break;
    case 2: setColor(0, 0, level); break;
    default: setColor(level, level, level); break;
  }
}

void setMode(Mode next) {
  mode = next;
  Serial.printf("[LED] mode=%s\n", MODE_NAMES[mode]);
  switch (mode) {
    case RED: setColor(BRIGHTNESS, 0, 0); break;
    case GREEN: setColor(0, BRIGHTNESS, 0); break;
    case BLUE: setColor(0, 0, BRIGHTNESS); break;
    case WHITE: setColor(BRIGHTNESS, BRIGHTNESS, BRIGHTNESS); break;
    case OFF: setColor(0, 0, 0); break;
    default: fadeStart = millis(); break;
  }
}

void readSerial() {
  if (!Serial.available()) return;
  switch (Serial.read()) {
    case 'a': setMode(AUTO); break;
    case 'r': setMode(RED); break;
    case 'g': setMode(GREEN); break;
    case 'b': setMode(BLUE); break;
    case 'w': setMode(WHITE); break;
    case 'o': setMode(OFF); break;
    case 'c':
      Serial.println("[TEST] crash on purpose");
      Serial.flush();
      abort();
  }
}

void readButton() {
  static bool wasDown = false;
  static uint32_t changedAt = 0;
  bool down = digitalRead(BUTTON_PIN) == LOW;
  if (down != wasDown && millis() - changedAt > 30) {
    wasDown = down;
    changedAt = millis();
    if (down) setMode(static_cast<Mode>((mode + 1) % MODE_COUNT));
  }
}

// The board has no current sensor, so every number below is made up. In auto mode
// it plays one minute of a typical firmware (boot, WiFi, MQTT, light sleep,
// brownout, I2C fault) so that each part of the FW Deck chart has data.
constexpr uint32_t CYCLE_MS = 60000;
constexpr uint32_t SAMPLE_MS = 20;

struct Line {
  uint32_t at;
  const char *text;
};
const Line SCRIPT[] = {
    {0, "ESP-ROM:esp32c3-api1 (simulated)"},
    {400, "I (400) boot: app start"},
    {2500, "I (2500) wifi: connecting"},
    {9000, "I (9000) wifi: got ip 192.168.1.42"},
    {22000, "I (22000) mqtt: publish 1.2 KB"},
    {28000, "I (28000) pm: entering light sleep"},
    {40000, "I (40000) pm: wake up"},
    {43250, "E (43250) Brownout detector was triggered"},
    {44000, "rst:0xf (BROWNOUT_RST) (simulated)"},
    {44400, "I (44400) app: state=Idle"},
    {51200, "E (51200) i2c: timeout addr 0x44"},
};
constexpr size_t LINES = sizeof(SCRIPT) / sizeof(SCRIPT[0]);

void playScript() {
  static uint32_t cycle = UINT32_MAX;
  static size_t next = 0;
  uint32_t elapsed = millis() - fadeStart;
  if (elapsed / CYCLE_MS != cycle) {
    cycle = elapsed / CYCLE_MS;
    next = 0;
  }
  while (next < LINES && elapsed % CYCLE_MS >= SCRIPT[next].at) Serial.println(SCRIPT[next++].text);
}

float noise() { return random(1000) / 1000.0f; }

float scriptedMilliamps(uint32_t t, bool &dip) {
  bool wifi = (t >= 2500 && t < 9000) || (t >= 40000 && t < 44000);
  float base = t < 2500 ? 95 : wifi ? 120 : t >= 22000 && t < 28000 ? 90 : t >= 28000 && t < 40000 ? 4 : 38;
  float milliamps = base + noise() * 7;
  if (wifi && random(100) < 3) milliamps += 110 + noise() * 60; // radio bursts
  if (t >= 48000 && t < 52000) milliamps += (t - 48000) * 0.009f;  // slow climb before the I2C fault
  dip = t >= 43200 && t < 43450;
  return dip ? 265 + noise() * 20 : milliamps;
}

void report() {
  float milliamps, volts;
  if (mode == AUTO) {
    bool dip;
    milliamps = scriptedMilliamps((millis() - fadeStart) % CYCLE_MS, dip);
    volts = 5.02f - milliamps * 0.0009f - (dip ? 0.42f : 0.0f) + noise() * 0.008f;
  } else {
    milliamps = 20.0f + (red + green + blue) * 20.0f / 255.0f;
    volts = 5.05f - milliamps * 0.002f;
  }
  Serial.printf("[PWR-SIM] V=%.3f I=%.1fmA\n", volts, milliamps);
}

void setup() {
  Serial.begin(115200);
  pinMode(BUTTON_PIN, INPUT_PULLUP);
  delay(1500); // let the USB port re-enumerate before the first lines
  Serial.println("[Boot] ESP32-C3 RGB test");
  Serial.printf("[Boot] reset reason=%d heap=%u\n", (int)esp_reset_reason(), ESP.getFreeHeap());
  fadeStart = millis(); // starts in auto mode without announcing it
}

void loop() {
  static uint32_t lastColor = 0, lastReport = 0;
  readSerial();
  readButton();
  if (mode == AUTO) {
    playScript();
    if (millis() - lastColor >= 20) {
      lastColor = millis();
      breathe();
    }
  }
  if (millis() - lastReport >= SAMPLE_MS) {
    lastReport = millis();
    report();
  }
}
