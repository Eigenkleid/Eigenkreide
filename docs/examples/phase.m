% SPDX-License-Identifier: MPL-2.0
% A complex function in color: the hue is the phase, and the rings are steps of the magnitude.
[x, y] = meshgrid(linspace(-3, 3, 900), linspace(-2.2, 2.2, 660));
z = x + 1i*y;
f = (z.^2 - 1) .* (z - 2 - 1i).^2 ./ (z.^2 + 2 + 2i);

hue = mod(angle(f)/(2*pi), 1);
ring = mod(log2(abs(f)), 1);
ray = mod(12*hue, 1);
value = 0.62 + 0.38*min(ring, ray).^0.3;
image([-3 3], [-2.2 2.2], hsv2rgb(cat(3, hue, 0.85*ones(size(hue)), value)));
axis xy equal tight
hold on
plot([-1 1 2], [0 0 1], 'wo', 'MarkerSize', 10, 'LineWidth', 2);
p = roots([1 0 2+2i])
plot(real(p), imag(p), 'wx', 'MarkerSize', 12, 'LineWidth', 2);
xlabel('Re z');
ylabel('Im z');
title('$f(z) = \frac{(z^2 - 1)(z - 2 - i)^2}{z^2 + 2 + 2i}$', 'Interpreter', 'latex', 'FontSize', 18);
