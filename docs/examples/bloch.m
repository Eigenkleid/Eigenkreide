% SPDX-License-Identifier: MPL-2.0
% A rotating field turns a spin upside down.
n = 3000;
t = linspace(0, 1, n);
w0 = 2*pi*9;    % precession
w1 = pi;        % strength of the pulse
Lx = [0 0 0; 0 0 -1; 0 1 0];
Ly = [0 0 1; 0 0 0; -1 0 0];
Lz = [0 -1 0; 1 0 0; 0 0 0];
M = zeros(3, n);
m = [0; 0; 1];
for k = 1:n
    M(:, k) = m;
    B = w1*(cos(w0*t(k))*Lx + sin(w0*t(k))*Ly);
    m = expm((w0*Lz + B)/(n - 1)) * m;
end
fprintf('Mz goes from 1 to %.4f\n', M(3, end));

[x, y, z] = sphere(36);
surf(x, y, z, 'FaceColor', [0.75 0.83 0.95], ...
    'FaceAlpha', 0.2, 'EdgeColor', [0.8 0.84 0.9]);
hold on
scatter3(M(1, :), M(2, :), M(3, :), 9, 2*t - 1, 'filled');
plot3([0 0], [0 0], [-1.2 1.2], 'k');
up = '$|{\uparrow}\rangle$';
down = '$|{\downarrow}\rangle$';
text(0, 0, 1.36, up, 'Interpreter', 'latex', 'FontSize', 18);
text(0, 0, -1.36, down, 'Interpreter', 'latex', 'FontSize', 18);
axis equal off
set(gca, 'Position', [0 0.02 1 0.88]);
view(38, 18);
colormap(turbo);
title('$\dot{\mathbf{M}} = \gamma\,\mathbf{M} \times \mathbf{B}(t)$', ...
    'Interpreter', 'latex', 'FontSize', 20);
