QT += quick qmltest widgets
CONFIG += console c++17
CONFIG -= app_bundle
TARGET = wheel-events
SOURCES += wheel.cpp
QMAKE_CXXFLAGS += $$(CXXFLAGS)
