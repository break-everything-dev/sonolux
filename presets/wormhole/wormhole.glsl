// Shared by the wormhole passes.

// The travelled distance wraps every PERIOD units (about an hour of loud
// music); the tunnel's path is periodic in it, so only fine wall texture
// can jump, and very rarely.
const float PERIOD = 65536.0;

// Travel speed (units per second) for a smoothed energy; shared by the
// travel pass and the tunnel pass (which needs it for motion blur).
float travelSpeed(float energy) {
    return p_speed * (1.0 + 12.0 * energy * energy);
}
