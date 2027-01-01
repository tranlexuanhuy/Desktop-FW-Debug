#include <Arduino.h>

// Wire a button between this pin and GND. Change the pin number to match your board.
#define BUTTON_PIN 4

int lastState = HIGH;
unsigned long lastChange = 0;

void setup() {
  Serial.begin(115200);
  pinMode(BUTTON_PIN, INPUT_PULLUP);
}

void loop() {
  int state = digitalRead(BUTTON_PIN);
  if (state != lastState && millis() - lastChange > 30) {
    lastChange = millis();
    lastState = state;
    Serial.println(state == LOW ? "Button PRESSED" : "Button RELEASED");
  }
}
