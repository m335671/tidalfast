void main() {
    vec2 uv = mod_uv();
    float t = u_time * u_speed * 0.4;
    vec2 p = uv * vec2(u_size.x / u_size.y, 1.0) * 3.0;
    for (int i = 0; i < 3; i++) {
        p += u_strength * vec2(sin(p.y * 1.3 + t), cos(p.x * 1.1 - t * 0.8));
    }
    vec2 at = 0.5 + 0.4 * vec2(sin(p.x * 0.7), cos(p.y * 0.7));
    vec3 before = texture(u_previous, at).rgb;
    vec3 after = texture(u_cover, at).rgb;
    o_color = vec4(mix(before, after, smoothstep(0.0, 1.0, u_mix)), 1.0);
}
