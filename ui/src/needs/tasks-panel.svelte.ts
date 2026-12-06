// Whether the tasks lie in the Needs you panel (TasksPanel) while the side
// covers the window. The list and the task's page are then drawn there and not
// in their own places under the side: one of each, so their commands, keys and
// open review stay single.

class TasksPanelState {
  open = $state(false);
}

export const tasksPanel = new TasksPanelState();
