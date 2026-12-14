// Upsample the half-resolution render (bilinear) to the output.
void main() {
    fragColor = vec4(texture(scene, vUv).rgb, 1.0);
}
