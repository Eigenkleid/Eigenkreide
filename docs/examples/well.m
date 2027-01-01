% SPDX-License-Identifier: MPL-2.0
% A particle in a double well goes through the barrier, although its energy is too low.
n = 500;
x = linspace(-3, 3, n)';
h = x(2) - x(1);
V = 1.5*(x.^2 - 2).^2;
e = ones(n, 1);
H = spdiags([-e 2*e -e]/(2*h^2), -1:1, n, n) + spdiags(V, 0, n, n);
[psi, E] = eig(full(H), 'vector');
psi = psi .* sign(sum(psi(1:n/2, :))) / sqrt(h);
E = E(1:5);
T = pi/(E(2) - E(1));
fprintf('State %d: energy %.4f\n', [1:5; E']);
fprintf('The particle is on the other side after the time %.1f.\n', T);

subplot(1, 2, 1);
plot(x, V, 'k', 'LineWidth', 2);
hold on
plot(x, E' + 0.6*psi(:, 1:5), 'LineWidth', 1.5);
ylim([0 10.5]);
xlabel('x');
ylabel('energy');
title('$\hat{H}\,\psi_n = E_n\,\psi_n$', 'Interpreter', 'latex');

subplot(1, 2, 2);
t = linspace(0, 2*T, 400);
wave = (psi(:, 1)*exp(-1i*E(1)*t) + psi(:, 2)*exp(-1i*E(2)*t)) / sqrt(2);
imagesc(x, t, abs(wave').^2);
axis xy
colormap(hot);
xlabel('x');
ylabel('time');
title('$|\Psi(x, t)|^2$', 'Interpreter', 'latex');
