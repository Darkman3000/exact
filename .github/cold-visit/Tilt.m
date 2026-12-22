#include "Tilt.h"
#define main pinnedHingeMain
#include "hinge_helper.m"
#undef main

int setDuoTestPose(const char *direction) {
    IOHIDEventSystemClientRef client = IOHIDEventSystemClientCreateWithType(NULL, kClientTypeSimple, NULL);
    if (!client) return 1;
    int status = send_orientation(client, direction);
    CFRelease(client);
    return status;
}
