import { Component, signal } from '@angular/core';

@Component({
  selector: 'app-root',
  // Component styles are scoped; the recipes come from the global stylesheet.
  styles: ['#toggle-size { opacity: 0.9 }'],
  template: `
    <button id="static" class="button danger lg">Static</button>
    <button id="dynamic" class="button" [class]="tone()" [class.lg]="large()">Dynamic</button>
    <button id="set-danger" (click)="tone.set('danger')">danger</button>
    <button id="toggle-size" (click)="large.set(!large())">size</button>
  `,
})
export class App {
  protected readonly tone = signal('');
  protected readonly large = signal(false);
}
