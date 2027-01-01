% SPDX-License-Identifier: MPL-2.0
% Light behind two slits, with sliders: a program with its own controls.
function slits
    figure('Name', 'Two slits', 'Position', [100 100 760 470]);
    top = axes('Position', [0.08 0.69 0.88 0.22]);
    bottom = axes('Position', [0.08 0.37 0.88 0.24]);
    uicontrol('Style', 'text', 'String', 'Distance', 'Position', [60 52 90 22]);
    d = uicontrol('Style', 'slider', 'Min', 5, 'Max', 80, 'Value', 32, 'Position', [150 52 420 22], 'Callback', @draw);
    uicontrol('Style', 'text', 'String', 'Width', 'Position', [60 20 90 22]);
    w = uicontrol('Style', 'slider', 'Min', 1, 'Max', 20, 'Value', 7, 'Position', [150 20 420 22], 'Callback', @draw);
    one = uicontrol('Style', 'checkbox', 'String', 'Only one slit', 'Position', [600 52 130 22], 'Callback', @draw);
    draw();

    function draw(varargin)
        s = linspace(-0.25, 0.25, 1200);
        a = pi*get(w, 'Value')*s;
        envelope = (sin(a + eps)./(a + eps)).^2;
        I = envelope;
        if ~get(one, 'Value')
            I = I .* cos(pi*get(d, 'Value')*s).^2;
        end
        imagesc(top, [-0.25 0.25], [0 1], repmat(sqrt(I), 40, 1));
        colormap(top, hot);
        set(top, 'XTick', [], 'YTick', []);
        title(top, 'The screen');
        plot(bottom, s, I, 'r', s, envelope, 'k--');
        grid(bottom, 'on');
        xlim(bottom, [-0.25 0.25]);
        ylim(bottom, [0 1.05]);
        xlabel(bottom, 'sin \theta');
        legend(bottom, 'intensity', 'one slit');
    end
end
