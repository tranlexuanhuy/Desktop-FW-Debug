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

// The board has no current sensor. These numbers are a rough estimate from the
// LED duty, only to give the FW Deck chart something to draw.
void report() {
  float milliamps = 20.0f + (red + green + blue) * 20.0f / 255.0f;
  float volts = 5.05f - milliamps * 0.002f; // pretend the supply sags under load
  Serial.printf("[PWR-SIM] V=%.3f I=%.1fmA rgb=%u,%u,%u\n", volts, milliamps, red, green, blue);
}

void setup() {
  Serial.begin(115200);
  pinMode(BUTTON_PIN, INPUT_PULLUP);
  delay(1500); // let the USB port re-enumerate before the first lines
  Serial.println("[Boot] ESP32-C3 RGB test");
  Serial.printf("[Boot] reset reason=%d heap=%u\n", (int)esp_reset_reason(), ESP.getFreeHeap());
  setMode(AUTO);
}

void loop() {
  static uint32_t lastColor = 0, lastReport = 0;
  readSerial();
  readButton();
  if (mode == AUTO && millis() - lastColor >= 20) {
    lastColor = millis();
    breathe();
  }
  if (millis() - lastReport >= 100) {
    lastReport = millis();
    report();
  }
}
