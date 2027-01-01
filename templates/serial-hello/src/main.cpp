#include <Arduino.h>

unsigned long last = 0;
int count = 0;

void setup() {
  Serial.begin(115200);
  Serial.println("Hello from FW Deck!");
}

void loop() {
  if (millis() - last >= 1000) {
    last = millis();
    Serial.printf("Running for %d seconds\n", ++count);
  }
  while (Serial.available()) {
    char c = Serial.read();
    Serial.printf("You sent: %c\n", c);
  }
}
